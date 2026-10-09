/**
 * What a Workbench window is allowed to be.
 *
 * A Workspace owner holds the Root, the Explorer, the Activity rail and the
 * generation controller; an Editor Window (ADR-0119) presents the same
 * Workspace and owns none of them. Both render the same Workbench, so every
 * difference between them is stated once here rather than as a branch at each
 * site that happens to notice.
 *
 * The window's chrome is not one of those differences. ADR-0126 gives an Editor
 * Window the Workspace window's fused title row, so neither role describes a
 * title bar at all.
 */
export type WorkbenchWindowRole = "workspace" | "editor";

export interface WorkbenchWindowCapabilities {
  readonly role: WorkbenchWindowRole;
  /** The Activity rail and the sidebars it selects between. */
  readonly activityBar: boolean;
  /** The Workspace Explorer Tool View; an Editor Window has no Root to show. */
  readonly explorer: boolean;
  /** Commands that pick or replace this Workspace's Root. */
  readonly workspaceRootActions: boolean;
  /**
   * Whether its Tool Dock layout is remembered across restarts (ADR-0173). An
   * Editor Window starts from the remembered layout but keeps none of its own.
   */
  readonly keepsLayout: boolean;
}

export function windowCapabilities(
  role: WorkbenchWindowRole,
): WorkbenchWindowCapabilities {
  const owner = role === "workspace";
  return {
    role,
    activityBar: owner,
    explorer: owner,
    workspaceRootActions: owner,
    keepsLayout: owner,
  };
}
