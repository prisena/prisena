/**
 * THROWAWAY UI PROTOTYPE — Variant A explores a tree-first Workspace Explorer
 * with inline remote-connection management. It is intentionally not a
 * production component or a reusable Explorer abstraction.
 */

import { useState } from "react";

import type { VariantProps } from "./prototypeTypes";

function toggleMember(values: Set<string>, value: string): Set<string> {
  const next = new Set(values);
  if (next.has(value)) {
    next.delete(value);
  } else {
    next.add(value);
  }
  return next;
}

function mountedRootLabel(bucket: string, prefix: string): string {
  const normalizedPrefix = prefix.replace(/^\/+|\/+$/g, "");
  return normalizedPrefix.length > 0
    ? `s3://${bucket}/${normalizedPrefix}`
    : `s3://${bucket}`;
}

export function VariantA({
  state,
  actions,
  statusBadge,
  sourceLabel,
}: VariantProps) {
  const [connectionsExpanded, setConnectionsExpanded] = useState(true);
  const [expandedConnectionIds, setExpandedConnectionIds] = useState<Set<string>>(
    () => new Set(state.connections.map((connection) => connection.id)),
  );
  const [expandedRootIds, setExpandedRootIds] = useState<Set<string>>(
    () => new Set(state.roots.map((root) => root.id)),
  );

  return (
    <section className="cxp-a__explorer" aria-labelledby="cxp-a-explorer-title">
      <header className="cxp-a__header">
        <div className="cxp-a__heading-copy">
          <p className="cxp-a__eyebrow">Workspace</p>
          <h2 className="cxp-a__title" id="cxp-a-explorer-title">
            Explorer
          </h2>
        </div>
        <div className="cxp-a__header-actions" aria-label="Workspace actions">
          <button
            className="cxp-a__icon-action"
            id="cxp-a-quick-mount"
            type="button"
            onClick={(event) => actions.openQuickMount(event.currentTarget.id)}
          >
            Quick mount
          </button>
          <button
            className="cxp-a__icon-action"
            id="cxp-a-header-create-connection"
            type="button"
            data-connection-create="true"
            onClick={(event) =>
              actions.createConnection(event.currentTarget.id)
            }
          >
            New connection
          </button>
        </div>
      </header>

      <div className="cxp-a__source-groups">
        <section className="cxp-a__source-group" aria-labelledby="cxp-a-local-title">
          <div className="cxp-a__source-heading">
            <h3 className="cxp-a__source-title" id="cxp-a-local-title">
              Local
            </h3>
            <span className="cxp-a__source-kind">On this Mac</span>
          </div>
          <div className="cxp-a__local-placeholder">
            <span className="cxp-a__tree-glyph" aria-hidden="true">
              ▾
            </span>
            <span className="cxp-a__local-name">Current Workspace Root</span>
            <span className="cxp-a__local-note">Existing local tree</span>
          </div>
        </section>

        <section
          className="cxp-a__source-group cxp-a__source-group--remote"
          aria-labelledby="cxp-a-remote-title"
        >
          <div className="cxp-a__source-heading">
            <h3 className="cxp-a__source-title" id="cxp-a-remote-title">
              Remote
            </h3>
            <span className="cxp-a__source-kind">S3-compatible</span>
          </div>

          <div className="cxp-a__connections-node">
            <div className="cxp-a__connections-row">
              <button
                className="cxp-a__disclosure"
                id="cxp-a-connections-disclosure"
                type="button"
                aria-expanded={connectionsExpanded}
                aria-controls="cxp-a-connections-list"
                onClick={() => setConnectionsExpanded((expanded) => !expanded)}
              >
                <span className="cxp-a__tree-glyph" aria-hidden="true">
                  {connectionsExpanded ? "▾" : "▸"}
                </span>
                <span className="cxp-a__connections-label">Connections</span>
                <span className="cxp-a__count">{state.connections.length}</span>
              </button>
              <button
                className="cxp-a__inline-action"
                id="cxp-a-create-connection"
                type="button"
                onClick={(event) =>
                  actions.createConnection(event.currentTarget.id)
                }
              >
                New
              </button>
            </div>

            {connectionsExpanded ? (
              <ul className="cxp-a__connection-list" id="cxp-a-connections-list">
                {state.connections.map((connection) => {
                  const connectionExpanded = expandedConnectionIds.has(
                    connection.id,
                  );
                  const connectionSelected =
                    state.selectedConnectionId === connection.id;
                  const connectionPanelId = `cxp-a-connection-panel-${connection.id}`;
                  const connectionRoots = state.roots.filter(
                    (root) => root.connectionId === connection.id,
                  );
                  const retryAvailable =
                    connection.availability === "locked" ||
                    connection.availability === "unavailable" ||
                    connection.availability === "expired" ||
                    connection.availability === "misconfigured" ||
                    connection.availability === "revoked";
                  const checking = connection.checkState === "checking";

                  return (
                    <li
                      className={
                        connectionSelected
                          ? "cxp-a__connection cxp-a__connection--selected"
                          : "cxp-a__connection"
                      }
                      key={connection.id}
                    >
                      <div className="cxp-a__connection-row">
                        <button
                          className="cxp-a__node-disclosure"
                          id={`cxp-a-connection-disclosure-${connection.id}`}
                          type="button"
                          aria-label={`${connectionExpanded ? "Collapse" : "Expand"} ${connection.name} connection`}
                          aria-expanded={connectionExpanded}
                          aria-controls={connectionPanelId}
                          onClick={() =>
                            setExpandedConnectionIds((values) =>
                              toggleMember(values, connection.id),
                            )
                          }
                        >
                          <span className="cxp-a__tree-glyph" aria-hidden="true">
                            {connectionExpanded ? "▾" : "▸"}
                          </span>
                        </button>
                        <button
                          className="cxp-a__connection-select"
                          id={`cxp-a-select-connection-${connection.id}`}
                          type="button"
                          data-connection-id={connection.id}
                          aria-current={connectionSelected ? "true" : undefined}
                          onClick={() => actions.selectConnection(connection.id)}
                        >
                          <span className="cxp-a__node-kind">Connection</span>
                          <span className="cxp-a__connection-name">
                            {connection.name}
                          </span>
                          <span className="cxp-a__connection-endpoint">
                            {connection.endpoint}
                          </span>
                        </button>
                        <div
                          className="cxp-a__connection-status"
                          aria-label={`Credential status: ${connection.availability}`}
                        >
                          {statusBadge(connection.availability)}
                          <span
                            className={`cxp-a__endpoint-state cxp-a__endpoint-state--${connection.endpointState}`}
                            aria-label={`Endpoint status: ${connection.endpointState}`}
                          >
                            {connection.endpointState === "reachable"
                              ? "Endpoint reachable"
                              : connection.endpointState === "unavailable"
                                ? "Endpoint unavailable"
                                : "Endpoint unchecked"}
                          </span>
                          {connection.transport === "http" ? (
                            <span
                              className="cxp-a__http-mark"
                              title="This Connection uses unencrypted HTTP transport"
                              aria-label="Unencrypted HTTP transport"
                            >
                              HTTP
                            </span>
                          ) : null}
                        </div>
                      </div>

                      {connectionExpanded ? (
                        <div className="cxp-a__connection-panel" id={connectionPanelId}>
                          <dl className="cxp-a__connection-facts">
                            <div className="cxp-a__fact">
                              <dt className="cxp-a__fact-label">Credential source</dt>
                              <dd className="cxp-a__fact-value">
                                {sourceLabel(connection.source)}
                                {connection.profileName
                                  ? ` · ${connection.profileName}`
                                  : null}
                              </dd>
                            </div>
                            <div className="cxp-a__fact">
                              <dt className="cxp-a__fact-label">Region</dt>
                              <dd className="cxp-a__fact-value">
                                {connection.region}
                              </dd>
                            </div>
                            <div className="cxp-a__fact">
                              <dt className="cxp-a__fact-label">Revision</dt>
                              <dd className="cxp-a__fact-value">
                                {connection.revision}
                              </dd>
                            </div>
                          </dl>

                          {connection.transport === "http" ? (
                            <p className="cxp-a__http-warning">
                              <strong className="cxp-a__http-warning-title">
                                HTTP connection
                              </strong>{" "}
                              Traffic to this endpoint is not encrypted.
                            </p>
                          ) : null}

                          <div
                            className="cxp-a__connection-actions"
                            aria-label={`Manage ${connection.name}`}
                          >
                            <button
                              className="cxp-a__inline-action"
                              id={`cxp-a-check-connection-${connection.id}`}
                              type="button"
                              disabled={checking}
                              onClick={() => actions.checkConnection(connection.id)}
                            >
                              {checking ? "Checking…" : "Check"}
                            </button>
                            {retryAvailable ? (
                              <button
                                className="cxp-a__inline-action"
                                id={`cxp-a-retry-connection-${connection.id}`}
                                type="button"
                                disabled={checking}
                                onClick={() => actions.retryConnection(connection.id)}
                              >
                                Retry
                              </button>
                            ) : null}
                            <button
                              className="cxp-a__inline-action"
                              id={`cxp-a-edit-connection-${connection.id}`}
                              type="button"
                              onClick={(event) =>
                                actions.editConnection(
                                  connection.id,
                                  event.currentTarget.id,
                                )
                              }
                            >
                              Edit
                            </button>
                            <button
                              className="cxp-a__inline-action"
                              id={`cxp-a-mount-root-${connection.id}`}
                              type="button"
                              onClick={(event) =>
                                actions.mountRoot(
                                  connection.id,
                                  event.currentTarget.id,
                                )
                              }
                            >
                              Mount root
                            </button>
                            <button
                              className="cxp-a__inline-action"
                              id={`cxp-a-revoke-previous-${connection.id}`}
                              type="button"
                              disabled={connection.previousRevisionCount === 0}
                              onClick={() =>
                                actions.revokePreviousRevisions(connection.id)
                              }
                            >
                              Revoke previous ({connection.previousRevisionCount})
                            </button>
                            <button
                              className="cxp-a__inline-action cxp-a__inline-action--danger"
                              id={`cxp-a-delete-connection-${connection.id}`}
                              type="button"
                              onClick={(event) =>
                                actions.requestDeleteConnection(
                                  connection.id,
                                  event.currentTarget.id,
                                )
                              }
                            >
                              Delete
                            </button>
                          </div>

                          <section
                            className="cxp-a__mounted-roots"
                            aria-labelledby={`cxp-a-mounted-roots-title-${connection.id}`}
                          >
                            <div className="cxp-a__nested-heading">
                              <h4
                                className="cxp-a__nested-title"
                                id={`cxp-a-mounted-roots-title-${connection.id}`}
                              >
                                Mounted roots
                              </h4>
                              <span className="cxp-a__count">
                                {connectionRoots.length}
                              </span>
                            </div>

                            {connectionRoots.length > 0 ? (
                              <ul className="cxp-a__root-list">
                                {connectionRoots.map((root) => {
                                  const rootExpanded = expandedRootIds.has(root.id);
                                  const rootSelected =
                                    state.selectedRootId === root.id;
                                  const targetsId = `cxp-a-targets-${root.id}`;

                                  return (
                                    <li
                                      className={
                                        rootSelected
                                          ? "cxp-a__root cxp-a__root--selected"
                                          : "cxp-a__root"
                                      }
                                      key={root.id}
                                      aria-busy={root.status === "loading"}
                                    >
                                      <div className="cxp-a__root-row">
                                        <button
                                          className="cxp-a__node-disclosure"
                                          id={`cxp-a-root-disclosure-${root.id}`}
                                          type="button"
                                          aria-label={`${rootExpanded ? "Collapse" : "Expand"} mounted root ${root.bucket}`}
                                          aria-expanded={rootExpanded}
                                          aria-controls={targetsId}
                                          onClick={() =>
                                            setExpandedRootIds((values) =>
                                              toggleMember(values, root.id),
                                            )
                                          }
                                        >
                                          <span
                                            className="cxp-a__tree-glyph"
                                            aria-hidden="true"
                                          >
                                            {rootExpanded ? "▾" : "▸"}
                                          </span>
                                        </button>
                                        <button
                                          className="cxp-a__root-select"
                                          id={`cxp-a-select-root-${root.id}`}
                                          type="button"
                                          data-root-id={root.id}
                                          aria-current={
                                            rootSelected ? "true" : undefined
                                          }
                                          onClick={() => actions.selectRoot(root.id)}
                                        >
                                          <span className="cxp-a__node-kind">
                                            Mounted root
                                          </span>
                                          <span className="cxp-a__root-name">
                                            {mountedRootLabel(root.bucket, root.prefix)}
                                          </span>
                                          <span className="cxp-a__root-region">
                                            {root.region}
                                          </span>
                                        </button>
                                        <div
                                          className="cxp-a__root-status"
                                          aria-label={`Root status: ${root.status}`}
                                        >
                                          {statusBadge(root.status)}
                                          {connection.transport === "http" ? (
                                            <span
                                              className="cxp-a__root-http-warning"
                                              title="This mounted Root uses an unencrypted HTTP Connection"
                                              aria-label="Mounted Root uses unencrypted HTTP transport"
                                            >
                                              HTTP
                                            </span>
                                          ) : null}
                                        </div>
                                      </div>

                                      <div
                                        className="cxp-a__root-actions"
                                        aria-label={`Manage mounted root ${root.bucket}`}
                                      >
                                        <button
                                          className="cxp-a__inline-action"
                                          id={`cxp-a-refresh-root-${root.id}`}
                                          type="button"
                                          disabled={root.status === "loading"}
                                          onClick={() => actions.refreshRoot(root.id)}
                                        >
                                          {root.status === "loading"
                                            ? "Refreshing…"
                                            : "Refresh"}
                                        </button>
                                        <button
                                          className="cxp-a__inline-action"
                                          id={`cxp-a-remove-root-${root.id}`}
                                          type="button"
                                          onClick={(event) =>
                                            actions.removeRoot(
                                              root.id,
                                              event.currentTarget.id,
                                            )
                                          }
                                        >
                                          Remove
                                        </button>
                                      </div>

                                      {root.error ? (
                                        <p className="cxp-a__root-error" role="status">
                                          {root.error}
                                        </p>
                                      ) : null}

                                      {rootExpanded ? (
                                        <div
                                          className="cxp-a__targets"
                                          id={targetsId}
                                        >
                                          <p className="cxp-a__targets-label">
                                            Targets
                                          </p>
                                          {root.targets.length > 0 ? (
                                            <ul className="cxp-a__target-list">
                                              {root.targets.map((target) => {
                                                const targetActive =
                                                  state.activeTargetId === target.id;
                                                const targetOpen =
                                                  target.open ||
                                                  state.openTargetIds.includes(
                                                    target.id,
                                                  );

                                                return (
                                                  <li
                                                    className={
                                                      targetActive
                                                        ? "cxp-a__target cxp-a__target--active"
                                                        : "cxp-a__target"
                                                    }
                                                    key={target.id}
                                                  >
                                                    <button
                                                      className="cxp-a__target-focus"
                                                      id={`cxp-a-focus-target-${root.id}-${target.id}`}
                                                      type="button"
                                                      aria-current={
                                                        targetActive
                                                          ? "page"
                                                          : undefined
                                                      }
                                                      onClick={() =>
                                                        actions.activateTarget(
                                                          root.id,
                                                          target.id,
                                                        )
                                                      }
                                                    >
                                                      <span
                                                        className="cxp-a__target-kind"
                                                        aria-hidden="true"
                                                      >
                                                        {target.kind}
                                                      </span>
                                                      <span className="cxp-a__target-name">
                                                        {target.name}
                                                      </span>
                                                      {targetOpen ? (
                                                        <span className="cxp-a__target-open">
                                                          Open
                                                        </span>
                                                      ) : null}
                                                      {targetActive ? (
                                                        <span className="cxp-a__target-active-label">
                                                          Focused
                                                        </span>
                                                      ) : null}
                                                    </button>
                                                  </li>
                                                );
                                              })}
                                            </ul>
                                          ) : (
                                            <p className="cxp-a__empty-state">
                                              No targets discovered. Refresh this
                                              root to check again.
                                            </p>
                                          )}
                                        </div>
                                      ) : null}
                                    </li>
                                  );
                                })}
                              </ul>
                            ) : (
                              <p className="cxp-a__empty-state">
                                This connection is configured, but it is not a
                                mounted root. Use Mount root to add a bucket or
                                prefix beneath it.
                              </p>
                            )}
                          </section>
                        </div>
                      ) : null}
                    </li>
                  );
                })}
              </ul>
            ) : null}
          </div>
        </section>
      </div>
    </section>
  );
}
