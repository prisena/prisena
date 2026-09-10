import { expect, test } from "bun:test";
import { decodeWorkspaceWindowGeometry } from "../src/api/workspaceWindowGeometry";
import { decodeWorkspaceWindowEvent } from "../src/api/workspaceWindowPlatform";
import { editorWindowId } from "../src/editorWindows";

const geometry = {
  ownerNativeLabel: "main",
  pointer: { screenX: -1000, screenY: 0, primaryButtonDown: false },
  windows: [{ nativeLabel: "main", screenX: -1500, screenY: -100, outerWidth: 1440, outerHeight: 920 }],
};

test("Workspace geometry preserves negative desktop coordinates without pixel scaling", () => {
  expect(decodeWorkspaceWindowGeometry(geometry)).toEqual(geometry);
});

test("native Window events contain one exact control identity", () => {
  expect(decodeWorkspaceWindowEvent({ kind: "focused", nativeLabel: "prisena-editor-1" }))
    .toEqual({ kind: "focused", nativeLabel: "prisena-editor-1" });
  expect(decodeWorkspaceWindowEvent({ kind: "closed", nativeLabel: "prisena-editor-1" }).kind).toBe("closed");
  for (const event of [null, [], {}, { kind: "resized", nativeLabel: "main" }, { kind: "closed", nativeLabel: "" }]) {
    expect(() => decodeWorkspaceWindowEvent(event)).toThrow();
  }
});

test("Editor Window routing accepts only its exact identity and finite placement", () => {
  expect(editorWindowId("#editor-window=editor-12&at-pointer=-1200.5,300.25")).toBe("editor-12");
  expect(editorWindowId("#editor-window=editor-12")).toBe("editor-12");
  expect(editorWindowId("#editor-window=editor-12&at-pointer")).toBe("editor-12");
  for (const hash of [
    "#editor-window=main", "#editor-window=editor-12&at-pointer=NaN,5",
    "#editor-window=editor-12&at-pointer=0,Infinity", "#editor-window=editor-12&at-pointer=1,2&other=x",
    "#editor-window=editor-12&at-pointer=,", "#editor-window=editor-12&at-pointer=0x1,2",
  ]) expect(editorWindowId(hash)).toBeNull();
});

test("malformed native coordinates and ambiguous window identities fail closed", () => {
  for (const value of [
    null,
    { ...geometry, pointer: { ...geometry.pointer, screenX: Number.NaN } },
    { ...geometry, pointer: { ...geometry.pointer, screenX: "100" } },
    { ...geometry, pointer: { ...geometry.pointer, primaryButtonDown: "false" } },
    { ...geometry, windows: [...geometry.windows, ...geometry.windows] },
    { ...geometry, windows: [{ ...geometry.windows[0], outerWidth: 0 }] },
    { ...geometry, windows: [{ ...geometry.windows[0], screenY: Infinity }] },
    { ...geometry, windows: [{ ...geometry.windows[0], nativeLabel: "" }] },
  ]) expect(() => decodeWorkspaceWindowGeometry(value)).toThrow();
});
