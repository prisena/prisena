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
      nativeTitlebar: false,
      workspaceRootActions: true,
    });
    // An Editor Window presents someone else's Workspace: no rail, no Explorer,
    // no command that would replace that Root, and AppKit's own title bar.
    expect(windowCapabilities("editor")).toEqual({
      role: "editor",
      activityBar: false,
      explorer: false,
      nativeTitlebar: true,
      workspaceRootActions: false,
    });
  });

  test("is pure, so one window's descriptor cannot be edited into another's", () => {
    const roles: readonly WorkbenchWindowRole[] = ["workspace", "editor"];
    for (const role of roles) {
      expect(windowCapabilities(role)).toEqual(windowCapabilities(role));
      expect(windowCapabilities(role)).not.toBe(windowCapabilities(role));
    }
    // Every capability but the title bar follows ownership of the Workspace.
    for (const role of roles) {
      const capabilities = windowCapabilities(role);
      expect(capabilities.nativeTitlebar).toBe(!capabilities.activityBar);
      expect(capabilities.explorer).toBe(capabilities.workspaceRootActions);
    }
  });
});
