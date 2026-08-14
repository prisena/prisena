// THROWAWAY PROTOTYPE — Variant C tests a task-first quick-mount flow; do not promote this component to production.

import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import type { VariantProps } from "./prototypeTypes";

type TaskStage =
  | "closed"
  | "choose"
  | "check"
  | "discovery"
  | "manual"
  | "manage";

type Connection = VariantProps["state"]["connections"][number];
type Root = VariantProps["state"]["roots"][number];

const DISCOVERED_BUCKETS = [
  { bucket: "analytics-prod", region: "us-east-1", hint: "12 prefixes" },
  { bucket: "events-archive", region: "us-west-2", hint: "4 prefixes" },
  { bucket: "shared-reference", region: "eu-west-1", hint: "Public catalog" },
] as const;

export function VariantC({
  state,
  actions,
  statusBadge,
  sourceLabel,
}: VariantProps) {
  const instanceId = useId().replaceAll(":", "");
  const connectButtonId = `cxp-c-connect-${instanceId}`;
  const manageButtonId = `cxp-c-manage-${instanceId}`;
  const panelTitleId = `cxp-c-panel-title-${instanceId}`;
  const panelDescriptionId = `cxp-c-panel-description-${instanceId}`;
  const treeHelpId = `cxp-c-tree-help-${instanceId}`;
  const manualPrefixHelpId = `cxp-c-prefix-help-${instanceId}`;

  const [stage, setStage] = useState<TaskStage>("closed");
  const [taskConnectionId, setTaskConnectionId] = useState(
    state.selectedConnectionId,
  );
  const [returnFocusId, setReturnFocusId] = useState(connectButtonId);
  const [expandedRoots, setExpandedRoots] = useState<ReadonlySet<string>>(
    () => new Set(state.roots.map((root) => root.id)),
  );
  const [focusedTreeItem, setFocusedTreeItem] = useState(
    `root:${state.selectedRootId}`,
  );
  const [manualBucket, setManualBucket] = useState("");
  const [manualPrefix, setManualPrefix] = useState("");
  const [manualRegion, setManualRegion] = useState("us-east-1");
  const [awaitingCreatedConnection, setAwaitingCreatedConnection] = useState(false);
  const panelHeadingRef = useRef<HTMLHeadingElement>(null);

  const taskConnection =
    state.connections.find((connection) => connection.id === taskConnectionId) ??
    state.connections[0];

  useEffect(() => {
    if (stage !== "closed") {
      panelHeadingRef.current?.focus();
    }
  }, [stage]);

  useEffect(() => {
    const focusKeyStillExists = state.roots.some(
      (root) =>
        focusedTreeItem === `root:${root.id}` ||
        root.targets.some(
          (target) => focusedTreeItem === `target:${root.id}:${target.id}`,
        ),
    );
    if (!focusKeyStillExists && state.roots[0]) {
      setFocusedTreeItem(`root:${state.roots[0].id}`);
    }
  }, [focusedTreeItem, state.roots]);

  useEffect(() => {
    if (!awaitingCreatedConnection || state.overlay !== "none") return;
    setAwaitingCreatedConnection(false);
    if (state.selectedConnectionId !== taskConnectionId) {
      setTaskConnectionId(state.selectedConnectionId);
      const connection = state.connections.find(
        (candidate) => candidate.id === state.selectedConnectionId,
      );
      setManualRegion(connection?.region === "auto" ? "us-east-1" : connection?.region ?? "us-east-1");
      setStage("check");
    }
  }, [awaitingCreatedConnection, state.connections, state.overlay, state.selectedConnectionId, taskConnectionId]);

  const openQuickMount = (triggerId: string) => {
    const connection = state.connections.find(
      (candidate) => candidate.id === state.selectedConnectionId,
    ) ?? state.connections[0];
    setReturnFocusId(triggerId);
    setTaskConnectionId(state.selectedConnectionId);
    setManualBucket("");
    setManualPrefix("");
    setManualRegion(connection?.region === "auto" ? "us-east-1" : connection?.region ?? "us-east-1");
    setStage("choose");
  };

  const openManager = (triggerId: string) => {
    setReturnFocusId(triggerId);
    setStage("manage");
    actions.openConnectionCenter(triggerId);
  };

  const closePanel = () => {
    setStage("closed");
    window.requestAnimationFrame(() => {
      document.getElementById(returnFocusId)?.focus();
    });
  };

  const chooseConnection = (connection: Connection) => {
    setTaskConnectionId(connection.id);
    actions.selectConnection(connection.id);
    setManualBucket("");
    setManualPrefix("");
    setManualRegion(connection.region === "auto" ? "us-east-1" : connection.region);
    setStage("check");
  };

  const inspectConnection = (connection: Connection, triggerId: string) => {
    setTaskConnectionId(connection.id);
    actions.selectConnection(connection.id);
    setReturnFocusId(triggerId);
    setStage("check");
  };

  const beginDiscovery = (connection: Connection, _triggerId: string, page = 1) => {
    setStage("discovery");
    actions.startDiscovery(connection.id, page);
  };

  const finishMount = (
    connection: Connection,
    bucket: string,
    prefix: string,
    region: string,
  ) => {
    actions.commitMount({
      connectionId: connection.id,
      bucket,
      prefix,
      region,
    });
    closePanel();
  };

  const toggleRoot = (rootId: string, force?: boolean) => {
    setExpandedRoots((current) => {
      const next = new Set(current);
      const shouldExpand = force ?? !next.has(rootId);
      if (shouldExpand) {
        next.add(rootId);
      } else {
        next.delete(rootId);
      }
      return next;
    });
  };

  const onTreeKeyDown = (event: ReactKeyboardEvent<HTMLUListElement>) => {
    const current = event.target as HTMLElement;
    if (!current.hasAttribute("data-cxp-tree-row")) {
      return;
    }

    const rows = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>("[data-cxp-tree-row]"),
    ).filter((row) => row.offsetParent !== null);
    const index = rows.indexOf(current);
    let next: HTMLElement | undefined;

    if (event.key === "ArrowDown") {
      next = rows[Math.min(index + 1, rows.length - 1)];
    } else if (event.key === "ArrowUp") {
      next = rows[Math.max(index - 1, 0)];
    } else if (event.key === "Home") {
      next = rows[0];
    } else if (event.key === "End") {
      next = rows.at(-1);
    } else if (event.key === "ArrowRight" && current.dataset.rootId) {
      toggleRoot(current.dataset.rootId, true);
      event.preventDefault();
      return;
    } else if (event.key === "ArrowLeft") {
      const rootId = current.dataset.rootId ?? current.dataset.parentRootId;
      if (!rootId) {
        return;
      }
      if (current.dataset.rootId && expandedRoots.has(rootId)) {
        toggleRoot(rootId, false);
      } else {
        event.currentTarget
          .querySelector<HTMLElement>(`[data-root-id="${rootId}"]`)
          ?.focus();
      }
      event.preventDefault();
      return;
    } else {
      return;
    }

    event.preventDefault();
    event.stopPropagation();
    next?.focus();
  };

  const onPanelKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closePanel();
      return;
    }

    if (event.key !== "Tab") {
      return;
    }

    const focusable = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>(
        "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex='-1'])",
      ),
    ).filter((element) => element.offsetParent !== null);
    const first = focusable[0];
    const last = focusable.at(-1);
    if (!first || !last) {
      event.preventDefault();
      return;
    }

    if (
      event.shiftKey &&
      (document.activeElement === first || document.activeElement === panelHeadingRef.current)
    ) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };

  const panelOpen = stage !== "closed";

  return (
    <section className="cxp-c__surface" aria-label="Task-first remote source prototype">
      <header className="cxp-c__header">
        <div className="cxp-c__heading-copy">
          <span className="cxp-c__eyebrow">Remote Explorer</span>
          <h2 className="cxp-c__title">Mounted locations</h2>
          <p className="cxp-c__subtitle">
            Connections stay out of the tree until they mount a bucket or prefix.
          </p>
        </div>
        <div className="cxp-c__header-actions">
          <button
            id={manageButtonId}
            className="cxp-c__button cxp-c__button--quiet"
            type="button"
            aria-haspopup="dialog"
            aria-expanded={stage === "manage"}
            data-focus-fallback="connection-manager"
            onClick={() => openManager(manageButtonId)}
          >
            Manage
          </button>
          <button
            id={connectButtonId}
            className="cxp-c__button cxp-c__button--primary"
            type="button"
            aria-haspopup="dialog"
            aria-expanded={panelOpen && stage !== "manage"}
            data-focus-fallback="quick-mount"
            onClick={() => openQuickMount(connectButtonId)}
          >
            <span className="cxp-c__button-icon" aria-hidden="true">＋</span>
            Connect or mount
          </button>
        </div>
      </header>

      <p id={treeHelpId} className="cxp-c__sr-only">
        Use Up and Down Arrow to move through mounted roots and targets. Use Right
        Arrow to expand a root and Left Arrow to collapse it or return to its root.
      </p>

      <div className="cxp-c__explorer">
        {state.roots.length === 0 ? (
          <div className="cxp-c__empty">
            <span className="cxp-c__empty-icon" aria-hidden="true">◇</span>
            <h3 className="cxp-c__empty-title">No remote locations mounted</h3>
            <p className="cxp-c__empty-copy">
              Choose a saved connection or create one, check access, then mount a
              bucket or prefix.
            </p>
            <button
              id={`cxp-c-empty-connect-${instanceId}`}
              className="cxp-c__button cxp-c__button--primary"
              type="button"
              onClick={(event) => openQuickMount(event.currentTarget.id)}
            >
              Connect or mount
            </button>
          </div>
        ) : (
          <ul
            className="cxp-c__tree"
            role="tree"
            aria-label="Mounted remote roots"
            aria-describedby={treeHelpId}
            onKeyDown={onTreeKeyDown}
          >
            {state.roots.map((root) => (
              <RootTreeItem
                key={root.id}
                root={root}
                connection={state.connections.find(
                  (connection) => connection.id === root.connectionId,
                )}
                selected={state.selectedRootId === root.id}
                expanded={expandedRoots.has(root.id)}
                focusedTreeItem={focusedTreeItem}
                activeTargetId={state.activeTargetId}
                openTargetIds={state.openTargetIds}
                statusBadge={statusBadge}
                onFocusTreeItem={setFocusedTreeItem}
                onToggle={() => toggleRoot(root.id)}
                onSelect={() => actions.selectRoot(root.id)}
                onRefresh={() => actions.refreshRoot(root.id)}
                onRemove={(triggerId) => actions.removeRoot(root.id, triggerId)}
                onCheckConnection={(triggerId) => {
                  const connection = state.connections.find(
                    (candidate) => candidate.id === root.connectionId,
                  );
                  if (connection) {
                    inspectConnection(connection, triggerId);
                  }
                }}
                onActivateTarget={(targetId) =>
                  actions.activateTarget(root.id, targetId)
                }
              />
            ))}
          </ul>
        )}
      </div>

      <footer className="cxp-c__footer">
        <span className="cxp-c__footer-count">
          {state.roots.length} mounted {state.roots.length === 1 ? "root" : "roots"}
        </span>
        <span className="cxp-c__footer-event" role="status" aria-live="polite">
          {state.announcement || state.lastEvent}
        </span>
      </footer>

      {panelOpen && (
        <div className="cxp-c__panel-scrim" onMouseDown={(event) => {
          if (event.target === event.currentTarget) {
            closePanel();
          }
        }}>
          <section
            className="cxp-c__task-panel"
            role="dialog"
            aria-modal={state.overlay === "none" ? "true" : undefined}
            aria-hidden={state.overlay !== "none" ? true : undefined}
            inert={state.overlay !== "none"}
            aria-labelledby={panelTitleId}
            aria-describedby={panelDescriptionId}
            onKeyDown={onPanelKeyDown}
          >
            <header className="cxp-c__panel-header">
              <div className="cxp-c__panel-heading-copy">
                <span className="cxp-c__panel-kicker">
                  {stage === "manage" ? "Connection manager" : "Quick mount"}
                </span>
                <h2
                  ref={panelHeadingRef}
                  id={panelTitleId}
                  className="cxp-c__panel-title"
                  tabIndex={-1}
                >
                  {panelTitle(stage)}
                </h2>
                <p id={panelDescriptionId} className="cxp-c__panel-description">
                  {panelDescription(stage)}
                </p>
              </div>
              <button
                className="cxp-c__icon-button"
                type="button"
                aria-label="Close task panel"
                onClick={closePanel}
              >
                <span aria-hidden="true">×</span>
              </button>
            </header>

            {stage !== "manage" && (
              <TaskProgress stage={stage} />
            )}

            <div className="cxp-c__panel-body">
              {stage === "choose" && (
                <ChooseStage
                  connections={state.connections}
                  statusBadge={statusBadge}
                  sourceLabel={sourceLabel}
                  onChoose={chooseConnection}
                  onCreate={(triggerId) => {
                    setAwaitingCreatedConnection(true);
                    actions.createConnection(triggerId);
                  }}
                  onManage={() => setStage("manage")}
                />
              )}

              {stage === "check" && taskConnection && (
                <CheckStage
                  connection={taskConnection}
                  statusBadge={statusBadge}
                  sourceLabel={sourceLabel}
                  onBack={() => setStage("choose")}
                  onCheck={() => actions.checkConnection(taskConnection.id)}
                  onRetry={() => actions.retryConnection(taskConnection.id)}
                  onEdit={(triggerId) =>
                    actions.editConnection(taskConnection.id, triggerId)
                  }
                  onDiscover={(triggerId) =>
                    beginDiscovery(taskConnection, triggerId)
                  }
                  onManual={() => setStage("manual")}
                />
              )}

              {stage === "check" && !taskConnection && (
                <div className="cxp-c__empty cxp-c__empty--compact" role="status">
                  <h3 className="cxp-c__empty-title">No connection selected</h3>
                  <p className="cxp-c__empty-copy">
                    Create a connection before checking access.
                  </p>
                  <button
                    className="cxp-c__button cxp-c__button--primary"
                    type="button"
                    onClick={() => actions.createConnection(connectButtonId)}
                  >
                    Create connection
                  </button>
                </div>
              )}

              {stage === "discovery" && taskConnection && (
                <DiscoveryStage
                  connection={taskConnection}
                  state={state}
                  onBack={() => setStage("check")}
                  onManual={() => setStage("manual")}
                  onRetry={(triggerId) =>
                    beginDiscovery(taskConnection, triggerId)
                  }
                  onLoadMore={(triggerId) => beginDiscovery(taskConnection, triggerId, 2)}
                  onSetOutcome={(outcome) => actions.setDiscoveryOutcome(taskConnection.id, outcome)}
                  onMount={(candidate) => finishMount(
                    taskConnection,
                    candidate.bucket,
                    "",
                    candidate.region,
                  )}
                />
              )}

              {stage === "manual" && taskConnection && (
                <ManualStage
                  connection={taskConnection}
                  bucket={manualBucket}
                  prefix={manualPrefix}
                  region={manualRegion}
                  prefixHelpId={manualPrefixHelpId}
                  onBucketChange={setManualBucket}
                  onPrefixChange={setManualPrefix}
                  onRegionChange={setManualRegion}
                  onBack={() => setStage("discovery")}
                  onSubmit={() => finishMount(
                    taskConnection,
                    manualBucket,
                    manualPrefix,
                    manualRegion,
                  )}
                />
              )}

              {stage === "manage" && (
                <ManageStage
                  connections={state.connections}
                  statusBadge={statusBadge}
                  sourceLabel={sourceLabel}
                  onMount={chooseConnection}
                  onCreate={(triggerId) => actions.createConnection(triggerId)}
                  onEdit={(connection, triggerId) =>
                    actions.editConnection(connection.id, triggerId)
                  }
                  onRetry={(connection) => actions.retryConnection(connection.id)}
                  onRevoke={(connection) =>
                    actions.revokePreviousRevisions(connection.id)
                  }
                  onDelete={(connection, triggerId) =>
                    actions.requestDeleteConnection(connection.id, triggerId)
                  }
                />
              )}
            </div>
          </section>
        </div>
      )}
    </section>
  );
}

interface RootTreeItemProps {
  root: Root;
  connection: Connection | undefined;
  selected: boolean;
  expanded: boolean;
  focusedTreeItem: string;
  activeTargetId: string | null;
  openTargetIds: string[];
  statusBadge: VariantProps["statusBadge"];
  onFocusTreeItem(key: string): void;
  onToggle(): void;
  onSelect(): void;
  onRefresh(): void;
  onRemove(triggerId: string): void;
  onCheckConnection(triggerId: string): void;
  onActivateTarget(targetId: string): void;
}

function RootTreeItem({
  root,
  connection,
  selected,
  expanded,
  focusedTreeItem,
  activeTargetId,
  openTargetIds,
  statusBadge,
  onFocusTreeItem,
  onToggle,
  onSelect,
  onRefresh,
  onRemove,
  onCheckConnection,
  onActivateTarget,
}: RootTreeItemProps) {
  const rootKey = `root:${root.id}`;
  const refreshId = `cxp-c-refresh-${root.id}`;
  const removeId = `cxp-c-remove-${root.id}`;
  const checkId = `cxp-c-check-root-${root.id}`;
  const groupId = `cxp-c-root-group-${root.id}`;

  return (
    <li className="cxp-c__tree-branch" role="none">
      <div
        className={`cxp-c__root-row${selected ? " cxp-c__root-row--selected" : ""}`}
      >
        <button
          className="cxp-c__tree-item cxp-c__tree-item--root"
          type="button"
          role="treeitem"
          aria-level={1}
          aria-expanded={expanded}
          aria-selected={selected}
          aria-busy={root.status === "loading"}
          aria-controls={groupId}
          data-cxp-tree-row="true"
          data-root-id={root.id}
          data-root-focus={root.id}
          tabIndex={focusedTreeItem === rootKey ? 0 : -1}
          onFocus={() => onFocusTreeItem(rootKey)}
          onClick={() => {
            onSelect();
            onToggle();
          }}
        >
          <span className="cxp-c__disclosure" aria-hidden="true">
            {expanded ? "⌄" : "›"}
          </span>
          <span className="cxp-c__root-icon" aria-hidden="true">▱</span>
          <span className="cxp-c__tree-copy">
            <strong className="cxp-c__tree-label">{root.bucket}</strong>
            <span className="cxp-c__tree-meta">
              {root.prefix ? `/${root.prefix}` : "Bucket root"} · {root.region}
            </span>
          </span>
          <span className="cxp-c__tree-status">{statusBadge(root.status)}</span>
          {connection?.transport === "http" && (
            <span
              className="cxp-c__http-mark"
              title="This mounted root uses unencrypted HTTP transport"
              aria-label="Unencrypted HTTP transport"
            >
              !
            </span>
          )}
        </button>
        <div className="cxp-c__root-actions" aria-label={`Actions for ${root.bucket}`}>
          <button
            id={refreshId}
            className="cxp-c__icon-button"
            type="button"
            aria-label={`Refresh ${root.bucket}`}
            disabled={root.status === "loading"}
            onClick={onRefresh}
          >
            <span aria-hidden="true">↻</span>
          </button>
          <button
            id={removeId}
            className="cxp-c__icon-button"
            type="button"
            aria-label={`Remove ${root.bucket} from Explorer`}
            onClick={() => onRemove(removeId)}
          >
            <span aria-hidden="true">−</span>
          </button>
        </div>
      </div>

      {root.status === "loading" && (
        <div className="cxp-c__root-feedback" role="status" aria-live="polite">
          <span className="cxp-c__spinner" aria-hidden="true" />
          Refreshing this root…
        </div>
      )}

      {root.status === "error" && (
        <div className="cxp-c__root-feedback cxp-c__root-feedback--error" role="alert">
          <span>{root.error || "The root listing could not be loaded."}</span>
          <button
            className="cxp-c__inline-button"
            type="button"
            onClick={onRefresh}
          >
            Retry refresh
          </button>
        </div>
      )}

      {root.status === "credentialUnavailable" && (
        <div className="cxp-c__root-feedback cxp-c__root-feedback--warning" role="alert">
          <span>Credentials are unavailable for this mounted root.</span>
          <button
            id={checkId}
            className="cxp-c__inline-button"
            type="button"
            onClick={() => onCheckConnection(checkId)}
          >
            Check connection
          </button>
        </div>
      )}

      {expanded && (
        <ul id={groupId} className="cxp-c__tree-group" role="group">
          {root.targets.length === 0 && root.status === "ready" ? (
            <li className="cxp-c__tree-empty" role="none">
              No supported targets in this prefix
            </li>
          ) : (
            root.targets.map((target) => {
              const targetKey = `target:${root.id}:${target.id}`;
              const active = activeTargetId === target.id;
              const open = target.open || openTargetIds.includes(target.id);
              return (
                <li key={target.id} className="cxp-c__tree-leaf" role="none">
                  <button
                    className={`cxp-c__tree-item cxp-c__tree-item--target${
                      active ? " cxp-c__tree-item--active" : ""
                    }`}
                    type="button"
                    role="treeitem"
                    aria-level={2}
                    aria-current={active ? "page" : undefined}
                    aria-selected={active}
                    data-cxp-tree-row="true"
                    data-parent-root-id={root.id}
                    tabIndex={focusedTreeItem === targetKey ? 0 : -1}
                    onFocus={() => onFocusTreeItem(targetKey)}
                    onClick={() => onActivateTarget(target.id)}
                  >
                    <span className="cxp-c__target-guide" aria-hidden="true" />
                    <span className="cxp-c__target-icon" aria-hidden="true">
                      {target.kind === "folder" ? "▸" : target.kind === "paimon" ? "▦" : "▤"}
                    </span>
                    <span className="cxp-c__tree-copy">
                      <span className="cxp-c__tree-label">{target.name}</span>
                      <span className="cxp-c__tree-meta">
                        {targetKindLabel(target.kind)}
                      </span>
                    </span>
                    {open && (
                      <span className="cxp-c__open-dot" aria-label="Open target">●</span>
                    )}
                  </button>
                </li>
              );
            })
          )}
        </ul>
      )}
    </li>
  );
}

function TaskProgress({ stage }: { stage: Exclude<TaskStage, "closed" | "manage"> }) {
  const current = stage === "choose" ? 0 : stage === "check" ? 1 : 2;
  const steps = ["Connection", "Local check", "Mount"];

  return (
    <ol className="cxp-c__steps" aria-label="Quick mount progress">
      {steps.map((label, index) => (
        <li
          key={label}
          className={`cxp-c__step${
            index < current
              ? " cxp-c__step--complete"
              : index === current
                ? " cxp-c__step--current"
                : ""
          }`}
          aria-current={index === current ? "step" : undefined}
        >
          <span className="cxp-c__step-index" aria-hidden="true">
            {index < current ? "✓" : index + 1}
          </span>
          <span className="cxp-c__step-label">{label}</span>
        </li>
      ))}
    </ol>
  );
}

interface ChooseStageProps {
  connections: Connection[];
  statusBadge: VariantProps["statusBadge"];
  sourceLabel: VariantProps["sourceLabel"];
  onChoose(connection: Connection): void;
  onCreate(triggerId: string): void;
  onManage(): void;
}

function ChooseStage({
  connections,
  statusBadge,
  sourceLabel,
  onChoose,
  onCreate,
  onManage,
}: ChooseStageProps) {
  const createId = "cxp-c-quick-create";
  return (
    <div className="cxp-c__stage">
      <section className="cxp-c__stage-section" aria-labelledby="cxp-c-saved-heading">
        <div className="cxp-c__section-heading-row">
          <div>
            <h3 id="cxp-c-saved-heading" className="cxp-c__section-title">
              Use a saved connection
            </h3>
            <p className="cxp-c__section-copy">Choose one to check before mounting.</p>
          </div>
          <button className="cxp-c__inline-button" type="button" onClick={onManage}>
            Manage all
          </button>
        </div>

        <div className="cxp-c__connection-options">
          {connections.map((connection) => (
            <button
              key={connection.id}
              className="cxp-c__connection-option"
              type="button"
              onClick={() => onChoose(connection)}
            >
              <span className="cxp-c__connection-glyph" aria-hidden="true">⌁</span>
              <span className="cxp-c__connection-copy">
                <strong className="cxp-c__connection-name">{connection.name}</strong>
                <span className="cxp-c__connection-endpoint">{connection.endpoint}</span>
                <span className="cxp-c__connection-source">
                  {sourceLabel(connection.source)} · revision {connection.revision}
                </span>
              </span>
              <span className="cxp-c__connection-status">
                {statusBadge(connection.availability)}
              </span>
              <span className="cxp-c__chevron" aria-hidden="true">›</span>
            </button>
          ))}
        </div>
      </section>

      <div className="cxp-c__or-divider" role="separator">
        <span>or</span>
      </div>

      <button
        id={createId}
        className="cxp-c__create-card"
        type="button"
        onClick={() => onCreate(createId)}
      >
        <span className="cxp-c__create-icon" aria-hidden="true">＋</span>
        <span className="cxp-c__create-copy">
          <strong>Create a connection</strong>
          <span>Add endpoint, region, and a credential source.</span>
        </span>
        <span className="cxp-c__chevron" aria-hidden="true">›</span>
      </button>
    </div>
  );
}

interface CheckStageProps {
  connection: Connection;
  statusBadge: VariantProps["statusBadge"];
  sourceLabel: VariantProps["sourceLabel"];
  onBack(): void;
  onCheck(): void;
  onRetry(): void;
  onEdit(triggerId: string): void;
  onDiscover(triggerId: string): void;
  onManual(): void;
}

function CheckStage({
  connection,
  statusBadge,
  sourceLabel,
  onBack,
  onCheck,
  onRetry,
  onEdit,
  onDiscover,
  onManual,
}: CheckStageProps) {
  const editId = `cxp-c-check-edit-${connection.id}`;
  const discoverId = `cxp-c-discover-${connection.id}`;
  const checking = connection.checkState === "checking";
  const ready = connection.availability === "ready";
  const failed = [
    "locked",
    "unavailable",
    "expired",
    "misconfigured",
    "revoked",
  ].includes(connection.availability);

  return (
    <div className="cxp-c__stage">
      <button className="cxp-c__back-button" type="button" onClick={onBack}>
        <span aria-hidden="true">←</span> Choose another connection
      </button>

      <section className="cxp-c__connection-summary">
        <div className="cxp-c__connection-summary-main">
          <span className="cxp-c__connection-glyph" aria-hidden="true">⌁</span>
          <div className="cxp-c__connection-copy">
            <h3 className="cxp-c__connection-name">{connection.name}</h3>
            <span className="cxp-c__connection-endpoint">{connection.endpoint}</span>
            <span className="cxp-c__connection-source">
              {connection.region} · {sourceLabel(connection.source)}
            </span>
            <span className={`cxp-c__endpoint-state cxp-c__endpoint-state--${connection.endpointState}`}>
              Endpoint {connection.endpointState}
            </span>
          </div>
          {statusBadge(connection.availability)}
        </div>
        <button
          id={editId}
          className="cxp-c__inline-button"
          type="button"
          onClick={() => onEdit(editId)}
        >
          Edit
        </button>
      </section>

      {connection.transport === "http" && <HttpWarning endpoint={connection.endpoint} />}

      <section className="cxp-c__check-card" aria-labelledby="cxp-c-check-heading">
        <h3 id="cxp-c-check-heading" className="cxp-c__section-title">
          Check local construction before browsing
        </h3>
        <p className="cxp-c__section-copy">
          Resolve the Source and construct signer/transport for this Revision. Send count stays zero.
        </p>

        {checking && (
          <div className="cxp-c__check-state cxp-c__check-state--loading" role="status" aria-live="polite">
            <span className="cxp-c__spinner" aria-hidden="true" />
            <span>
              <strong>Resolving credentials and transport locally…</strong>
              <small>No endpoint or bucket request is sent by Connection Check.</small>
            </span>
          </div>
        )}

        {!checking && ready && (
          <div className="cxp-c__check-state cxp-c__check-state--success" role="status">
            <span className="cxp-c__check-icon" aria-hidden="true">✓</span>
            <span>
              <strong>Local construction check passed</strong>
              <small>The current Revision can now start an explicit remote operation.</small>
            </span>
          </div>
        )}

        {!checking && failed && (
          <div className="cxp-c__check-state cxp-c__check-state--error" role="alert">
            <span className="cxp-c__check-icon" aria-hidden="true">!</span>
            <span>
              <strong>{availabilityTitle(connection.availability)}</strong>
              <small>{availabilityHelp(connection.availability)}</small>
            </span>
          </div>
        )}

        {!checking && !ready && !failed && (
          <div className="cxp-c__check-state" role="status">
            <span className="cxp-c__check-icon" aria-hidden="true">?</span>
            <span>
              <strong>Not checked yet</strong>
              <small>Run the zero-send local construction check for this saved Revision.</small>
            </span>
          </div>
        )}

        <div className="cxp-c__stage-actions">
          {!ready && (
            <button
              className="cxp-c__button cxp-c__button--primary"
              type="button"
              disabled={checking}
              onClick={failed ? onRetry : onCheck}
            >
              {checking ? "Checking…" : failed ? "Retry local setup" : "Check local setup"}
            </button>
          )}
          {ready && (
            <>
              <button
                id={discoverId}
                className="cxp-c__button cxp-c__button--primary"
                type="button"
                onClick={() => onDiscover(discoverId)}
              >
                Discover buckets
              </button>
              <button
                className="cxp-c__button cxp-c__button--secondary"
                type="button"
                onClick={onManual}
              >
                Enter bucket manually
              </button>
            </>
          )}
        </div>
      </section>
    </div>
  );
}

interface DiscoveryStageProps {
  connection: Connection;
  state: VariantProps["state"];
  onBack(): void;
  onManual(): void;
  onRetry(triggerId: string): void;
  onLoadMore(triggerId: string): void;
  onSetOutcome(outcome: "permissionDenied" | "unsupported" | "failed" | "staleDiscarded"): void;
  onMount(candidate: (typeof DISCOVERED_BUCKETS)[number]): void;
}

function DiscoveryStage({
  connection,
  state,
  onBack,
  onManual,
  onRetry,
  onLoadMore,
  onSetOutcome,
  onMount,
}: DiscoveryStageProps) {
  const outcome =
    state.discovery.connectionId === connection.id &&
    state.discovery.revision === connection.revision
      ? state.discovery.outcome
      : state.discovery.connectionId === connection.id
        ? "staleDiscarded"
        : "idle";
  const retryId = `cxp-c-discovery-retry-${connection.id}`;

  return (
    <div className="cxp-c__stage">
      <button className="cxp-c__back-button" type="button" onClick={onBack}>
        <span aria-hidden="true">←</span> Back to access check
      </button>

      <section className="cxp-c__manual-shortcut" aria-labelledby="cxp-c-manual-shortcut-title">
        <div>
          <h3 id="cxp-c-manual-shortcut-title" className="cxp-c__section-title">
            Know the bucket already?
          </h3>
          <p className="cxp-c__section-copy">
            Manual bucket and prefix entry remains available during every discovery state.
          </p>
        </div>
        <button
          className="cxp-c__button cxp-c__button--secondary"
          type="button"
          onClick={onManual}
        >
          Enter manually
        </button>
      </section>

      {connection.transport === "http" && <HttpWarning endpoint={connection.endpoint} />}

      <section className="cxp-c__discovery-card" aria-labelledby="cxp-c-discovery-heading">
        <div className="cxp-c__section-heading-row">
          <div>
            <h3 id="cxp-c-discovery-heading" className="cxp-c__section-title">
              Discoverable buckets
            </h3>
            <p className="cxp-c__section-copy">
              {connection.name} · revision {connection.revision}
            </p>
          </div>
          {outcome !== "loading" && outcome !== "available" && (
            <button
              id={retryId}
              className="cxp-c__inline-button"
              type="button"
              onClick={() => onRetry(retryId)}
            >
              {outcome === "idle" ? "Start discovery" : "Retry"}
            </button>
          )}
        </div>

        {outcome === "loading" && (
          <div className="cxp-c__discovery-state" role="status" aria-live="polite">
            <span className="cxp-c__spinner" aria-hidden="true" />
            <div>
              <strong>Looking for buckets…</strong>
              <p>Page {state.discovery.page || 1}; you can enter one manually now.</p>
            </div>
          </div>
        )}

        {outcome === "idle" && (
          <div className="cxp-c__discovery-state" role="status">
            <span className="cxp-c__discovery-icon" aria-hidden="true">⌕</span>
            <div>
              <strong>Discovery has not started</strong>
              <p>List accessible buckets, or skip discovery and enter one manually.</p>
            </div>
          </div>
        )}

        {outcome === "permissionDenied" && (
          <DiscoveryFailure
            title="Bucket discovery was denied"
            detail="The credentials may still access a known bucket. Enter it manually or retry after changing policy."
          />
        )}

        {outcome === "unsupported" && (
          <DiscoveryFailure
            title="This endpoint cannot list buckets"
            detail="Discovery is optional. Use manual entry to mount an exact bucket and prefix."
          />
        )}

        {outcome === "failed" && (
          <DiscoveryFailure
            title="Discovery could not finish"
            detail="The endpoint returned an unexpected error. Retry, or continue with manual entry."
          />
        )}

        {outcome === "staleDiscarded" && (
          <DiscoveryFailure
            title="An older discovery result was discarded"
            detail="The connection revision changed while the request was running. Retry against the current revision."
          />
        )}

        {outcome === "available" && (
          <div className="cxp-c__bucket-results">
            <div className="cxp-c__result-summary" role="status" aria-live="polite">
              Page {state.discovery.page || 1} · {DISCOVERED_BUCKETS.length} buckets shown
            </div>
            <ul className="cxp-c__bucket-list" aria-label="Discovered buckets">
              {DISCOVERED_BUCKETS.map((candidate) => {
                return (
                  <li key={candidate.bucket} className="cxp-c__bucket-row">
                    <span className="cxp-c__bucket-icon" aria-hidden="true">▱</span>
                    <span className="cxp-c__bucket-copy">
                      <strong>{candidate.bucket}</strong>
                      <small>{candidate.region} · {candidate.hint}</small>
                    </span>
                    <button
                      id={`cxp-c-mount-${connection.id}-${candidate.bucket}`}
                      className="cxp-c__button cxp-c__button--secondary"
                      type="button"
                      onClick={() => onMount(candidate)}
                    >
                      Mount
                    </button>
                  </li>
                );
              })}
            </ul>
            {state.discovery.hasNextPage && (
              <button
                className="cxp-c__button cxp-c__button--quiet cxp-c__button--full"
                type="button"
                onClick={() => onLoadMore(retryId)}
              >
                Load more buckets
              </button>
            )}
          </div>
        )}
      </section>

      <details className="cxp-c__scenario-controls">
        <summary>Prototype discovery outcomes</summary>
        <div>
          <button type="button" onClick={() => onSetOutcome("permissionDenied")}>Permission denied</button>
          <button type="button" onClick={() => onSetOutcome("unsupported")}>Unsupported</button>
          <button type="button" onClick={() => onSetOutcome("failed")}>Failed</button>
          <button type="button" onClick={() => onSetOutcome("staleDiscarded")}>Stale result</button>
        </div>
      </details>
    </div>
  );
}

function DiscoveryFailure({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="cxp-c__discovery-state cxp-c__discovery-state--error" role="alert">
      <span className="cxp-c__discovery-icon" aria-hidden="true">!</span>
      <div>
        <strong>{title}</strong>
        <p>{detail}</p>
      </div>
    </div>
  );
}

interface ManualStageProps {
  connection: Connection;
  bucket: string;
  prefix: string;
  region: string;
  prefixHelpId: string;
  onBucketChange(value: string): void;
  onPrefixChange(value: string): void;
  onRegionChange(value: string): void;
  onBack(): void;
  onSubmit(triggerId: string): void;
}

function ManualStage({
  connection,
  bucket,
  prefix,
  region,
  prefixHelpId,
  onBucketChange,
  onPrefixChange,
  onRegionChange,
  onBack,
  onSubmit,
}: ManualStageProps) {
  const submitId = `cxp-c-manual-mount-${connection.id}`;

  return (
    <div className="cxp-c__stage">
      <button className="cxp-c__back-button" type="button" onClick={onBack}>
        <span aria-hidden="true">←</span> Back to discovery
      </button>

      {connection.transport === "http" && <HttpWarning endpoint={connection.endpoint} />}

      <form
        className="cxp-c__manual-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (bucket.trim()) {
            onSubmit(submitId);
          }
        }}
      >
        <div className="cxp-c__form-context">
          <span className="cxp-c__form-context-label">Using</span>
          <strong>{connection.name}</strong>
          <span>{connection.endpoint}</span>
        </div>

        <label className="cxp-c__field">
          <span className="cxp-c__field-label">Bucket</span>
          <input
            className="cxp-c__input"
            name="bucket"
            value={bucket}
            required
            autoComplete="off"
            placeholder="analytics-prod"
            onChange={(event) => onBucketChange(event.target.value)}
          />
        </label>

        <label className="cxp-c__field">
          <span className="cxp-c__field-label">Bucket region</span>
          <input
            className="cxp-c__input"
            name="region"
            value={region}
            required
            autoComplete="off"
            placeholder="us-east-1"
            onChange={(event) => onRegionChange(event.target.value)}
          />
        </label>

        <label className="cxp-c__field">
          <span className="cxp-c__field-label">Prefix <small>Optional</small></span>
          <input
            className="cxp-c__input"
            name="prefix"
            value={prefix}
            autoComplete="off"
            placeholder="warehouse/curated/"
            aria-describedby={prefixHelpId}
            onChange={(event) => onPrefixChange(event.target.value)}
          />
          <span id={prefixHelpId} className="cxp-c__field-help">
            Mount only this path beneath the bucket. Leave blank for the bucket root.
          </span>
        </label>

        <div className="cxp-c__mount-preview" aria-live="polite">
          <span className="cxp-c__mount-preview-label">Will mount</span>
          <code>
            s3://{bucket.trim() || "bucket"}/{normalisePrefix(prefix)}
          </code>
        </div>

        <div className="cxp-c__stage-actions">
          <button
            id={submitId}
            className="cxp-c__button cxp-c__button--primary"
            type="submit"
            disabled={!bucket.trim() || !region.trim()}
          >
            Mount in Explorer
          </button>
          <button className="cxp-c__button cxp-c__button--quiet" type="button" onClick={onBack}>
            Cancel
          </button>
        </div>
      </form>
    </div>
  );
}

interface ManageStageProps {
  connections: Connection[];
  statusBadge: VariantProps["statusBadge"];
  sourceLabel: VariantProps["sourceLabel"];
  onMount(connection: Connection): void;
  onCreate(triggerId: string): void;
  onEdit(connection: Connection, triggerId: string): void;
  onRetry(connection: Connection): void;
  onRevoke(connection: Connection): void;
  onDelete(connection: Connection, triggerId: string): void;
}

function ManageStage({
  connections,
  statusBadge,
  sourceLabel,
  onMount,
  onCreate,
  onEdit,
  onRetry,
  onRevoke,
  onDelete,
}: ManageStageProps) {
  const createId = "cxp-c-manager-create";

  return (
    <div className="cxp-c__stage cxp-c__stage--manage">
      <div className="cxp-c__manager-toolbar">
        <p className="cxp-c__section-copy">
          Saved connections live here, not in the Explorer hierarchy.
        </p>
        <button
          id={createId}
          className="cxp-c__button cxp-c__button--primary"
          type="button"
          onClick={() => onCreate(createId)}
        >
          Create connection
        </button>
      </div>

      <ul className="cxp-c__manager-list" aria-label="Saved connections">
        {connections.map((connection) => {
          const editId = `cxp-c-manager-edit-${connection.id}`;
          const deleteId = `cxp-c-manager-delete-${connection.id}`;
          return (
            <li key={connection.id} className="cxp-c__manager-card">
              <div className="cxp-c__manager-card-main">
                <span className="cxp-c__connection-glyph" aria-hidden="true">⌁</span>
                <div className="cxp-c__connection-copy">
                  <div className="cxp-c__connection-title-row">
                    <strong className="cxp-c__connection-name">{connection.name}</strong>
                    {statusBadge(connection.availability)}
                  </div>
                  <span className="cxp-c__connection-endpoint">{connection.endpoint}</span>
                  <span className="cxp-c__connection-source">
                    {connection.region} · {sourceLabel(connection.source)} · revision {connection.revision}
                  </span>
                  <span className={`cxp-c__endpoint-state cxp-c__endpoint-state--${connection.endpointState}`}>
                    Last endpoint observation: {connection.endpointState}
                  </span>
                </div>
              </div>

              {connection.transport === "http" && (
                <HttpWarning endpoint={connection.endpoint} compact />
              )}

              <div className="cxp-c__manager-actions">
                <button
                  className="cxp-c__button cxp-c__button--secondary"
                  type="button"
                  onClick={() => onMount(connection)}
                >
                  Mount
                </button>
                <button
                  id={editId}
                  className="cxp-c__button cxp-c__button--quiet"
                  type="button"
                  onClick={() => onEdit(connection, editId)}
                >
                  Edit
                </button>
                <button
                  className="cxp-c__button cxp-c__button--quiet"
                  type="button"
                  disabled={connection.checkState === "checking"}
                  onClick={() => onRetry(connection)}
                >
                  {connection.checkState === "checking" ? "Checking…" : "Retry access"}
                </button>
                <button
                  className="cxp-c__button cxp-c__button--quiet"
                  type="button"
                  disabled={connection.previousRevisionCount === 0}
                  title={
                    connection.previousRevisionCount === 0
                      ? "No previous revisions to revoke"
                      : undefined
                  }
                  onClick={() => onRevoke(connection)}
                >
                  Revoke old ({connection.previousRevisionCount})
                </button>
                <button
                  id={deleteId}
                  className="cxp-c__button cxp-c__button--danger"
                  type="button"
                  onClick={() => onDelete(connection, deleteId)}
                >
                  Delete
                </button>
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function HttpWarning({ endpoint, compact = false }: { endpoint: string; compact?: boolean }) {
  return (
    <div
      className={`cxp-c__http-warning${compact ? " cxp-c__http-warning--compact" : ""}`}
      role="alert"
    >
      <span className="cxp-c__http-warning-icon" aria-hidden="true">!</span>
      <div>
        <strong>Unencrypted HTTP endpoint</strong>
        <p>
          {endpoint} sends object requests without transport encryption. Continue only
          on a network you trust.
        </p>
      </div>
    </div>
  );
}

function panelTitle(stage: TaskStage) {
  switch (stage) {
    case "choose":
      return "Connect or mount";
    case "check":
      return "Check local setup";
    case "discovery":
      return "Choose a bucket";
    case "manual":
      return "Enter a location";
    case "manage":
      return "Manage connections";
    case "closed":
      return "Connect or mount";
  }
}

function panelDescription(stage: TaskStage) {
  switch (stage) {
    case "choose":
      return "Start with an existing connection or create a new one.";
    case "check":
      return "Resolve the current Revision locally before an explicit remote operation.";
    case "discovery":
      return "Discover buckets when available, or enter an exact location manually.";
    case "manual":
      return "Mount one bucket root or a narrower prefix in Explorer.";
    case "manage":
      return "Edit, retry, revoke previous revisions, or delete saved connections.";
    case "closed":
      return "";
  }
}

function targetKindLabel(kind: Root["targets"][number]["kind"]) {
  switch (kind) {
    case "folder":
      return "Folder";
    case "parquet":
      return "Parquet target";
    case "paimon":
      return "Paimon table";
  }
}

function availabilityTitle(value: Connection["availability"]) {
  switch (value) {
    case "locked":
      return "Credentials are locked";
    case "unavailable":
      return "Credentials are unavailable";
    case "expired":
      return "Credentials have expired";
    case "misconfigured":
      return "Connection is misconfigured";
    case "revoked":
      return "This revision was revoked";
    case "unchecked":
      return "Not checked yet";
    case "ready":
      return "Local setup ready";
  }
}

function availabilityHelp(value: Connection["availability"]) {
  switch (value) {
    case "locked":
      return "Unlock the credential source, then retry the current revision.";
    case "unavailable":
      return "The configured credential source could not provide credentials.";
    case "expired":
      return "Refresh the credential source or edit this connection.";
    case "misconfigured":
      return "Edit the endpoint, region, or credential source before retrying.";
    case "revoked":
      return "Choose or create a current connection revision.";
    case "unchecked":
      return "Run an access check for this saved revision.";
    case "ready":
      return "The current connection revision is ready to mount.";
  }
}

function normalisePrefix(prefix: string) {
  const trimmed = prefix.trim().replace(/^\/+/, "");
  if (!trimmed) {
    return "";
  }
  return trimmed.endsWith("/") ? trimmed : `${trimmed}/`;
}

export default VariantC;
