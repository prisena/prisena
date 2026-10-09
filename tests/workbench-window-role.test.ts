import { describe, expect, test } from "bun:test";
import {
  windowCapabilities,
  type WorkbenchWindowRole,
} from "../src/components/workbench/workbenchWindowRole";

describe("Workbench window role", () => {
  test("states what each kind of window owns, in one place", () => {
    expect(windowCapabilities("workspace")).toEqual({
      role: "workspace",
      activityBar: true,
      explorer: true,
      workspaceRootActions: true,
      keepsLayout: true,
    });
    // An Editor Window presents someone else's Workspace: no rail, no Explorer,
    // no command that would replace that Root and no layout of its own to keep.
    expect(windowCapabilities("editor")).toEqual({
      role: "editor",
      activityBar: false,
      explorer: false,
      workspaceRootActions: false,
      keepsLayout: false,
    });
  });

  test("is pure, so one window's descriptor cannot be edited into another's", () => {
    const roles: readonly WorkbenchWindowRole[] = ["workspace", "editor"];
    for (const role of roles) {
      expect(windowCapabilities(role)).toEqual(windowCapabilities(role));
      expect(windowCapabilities(role)).not.toBe(windowCapabilities(role));
    }
    // Every remaining capability follows ownership of the Workspace.
    for (const role of roles) {
      const capabilities = windowCapabilities(role);
      expect(capabilities.explorer).toBe(capabilities.activityBar);
      expect(capabilities.explorer).toBe(capabilities.workspaceRootActions);
      expect(capabilities.explorer).toBe(capabilities.keepsLayout);
    }
  });

  test("claims no native title bar, because both windows wear the same chrome", () => {
    // ADR-0126 removes the capability rather than reporting it false: the two
    // windows differ in what they may do, never in how their title row is drawn.
    for (const role of ["workspace", "editor"] as const) {
      expect(Object.keys(windowCapabilities(role))).toEqual([
        "role",
        "activityBar",
        "explorer",
        "workspaceRootActions",
        "keepsLayout",
      ]);
      expect(windowCapabilities(role)).not.toHaveProperty("nativeTitlebar");
    }
  });
});
