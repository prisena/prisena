/**
 * What a Workbench window is allowed to be.
 *
 * A Workspace owner holds the Root, the Explorer, the Activity rail and the
 * generation controller; an Editor Window (ADR-0119) presents the same
 * Workspace and owns none of them. Both render the same Workbench, so every
 * difference between them is stated once here rather than as a branch at each
 * site that happens to notice.
 */
export type WorkbenchWindowRole = "workspace" | "editor";

export interface WorkbenchWindowCapabilities {
  readonly role: WorkbenchWindowRole;
  /** The Activity rail and the sidebars it selects between. */
  readonly activityBar: boolean;
  /** The Workspace Explorer Tool View; an Editor Window has no Root to show. */
  readonly explorer: boolean;
  /** AppKit draws this window's title bar (ADR-0120), so the HTML row is a toolbar. */
  readonly nativeTitlebar: boolean;
  /** Commands that pick or replace this Workspace's Root. */
  readonly workspaceRootActions: boolean;
}

export function windowCapabilities(
  role: WorkbenchWindowRole,
): WorkbenchWindowCapabilities {
  const owner = role === "workspace";
  return {
    role,
    activityBar: owner,
    explorer: owner,
    nativeTitlebar: !owner,
    workspaceRootActions: owner,
  };
}
