import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  dropNativeWorkspaceTab,
  SortableWorkspaceTab,
  WorkspaceTabDnd,
} from "../src/components/workbench/WorkspaceTabDnd";
import {
  activeNativeWorkspaceTabDrag,
  beginNativeWorkspaceTabDrag,
  createNativeWorkspaceTabDrag,
  finishNativeWorkspaceTabDrag,
  WORKSPACE_TAB_DRAG_TYPE,
} from "../src/workbench/nativeWorkspaceTabDrag";

const source = { tabId: "file-1", paneId: "child-pane", title: "Retained file" };
const outside = {
  clientX: -80, clientY: 150, screenX: 200, screenY: 300, buttons: 0, dropEffect: "none",
};
const viewport = { innerWidth: 1000, innerHeight: 700 };

function transferFixture() {
  const entries = new Map<string, string>();
  const images: Array<{ image: Element; x: number; y: number }> = [];
  const transfer = {
    get types() { return [...entries.keys()]; },
    getData: (type: string) => entries.get(type) ?? "",
    setData(type: string, value: string) { entries.set(type, value); },
    setDragImage(image: Element, x: number, y: number) { images.push({ image, x, y }); },
    effectAllowed: "uninitialized",
    dropEffect: "none",
  } as unknown as DataTransfer;
  return { transfer, images };
}

function surfaceFixture(elements: Array<{ selector: string; dataset: Record<string, string>; rect?: number[] }>) {
  return {
    querySelectorAll(selector: string) {
      return elements.filter((element) => element.selector === selector).map(({ dataset, rect }) => {
        const [left, top, right, bottom] = rect ?? [0, 0, 1000, 700];
        return { dataset, getBoundingClientRect: () => ({ left, top, right, bottom }) };
      });
    },
  } as unknown as Pick<Document, "querySelectorAll">;
}

function dropFixture(transfer: DataTransfer, point = { clientX: 200, clientY: 200 }) {
  return {
    dataTransfer: transfer, ...point, shiftKey: false, altKey: false,
    prevented: false,
    preventDefault() { this.prevented = true; },
    stopPropagation() {},
  };
}

function destinationFixture() {
  const moves: unknown[][] = [];
  const splits: unknown[][] = [];
  return {
    moves, splits,
    actions: {
      onMove(...args: [string, string, number]) { moves.push(args); },
      onSplit(...args: [string, string, string]) { splits.push(args); },
    },
  };
}

test("the actual Tab handle uses the native drag session so its image crosses windows", () => {
  const markup = renderToStaticMarkup(
    <WorkspaceTabDnd
      onActivate={() => {}}
      onMove={() => {}}
      onSplit={() => {}}
      onMoveGroup={() => {}}
      onSplitGroup={() => {}}
    >
      {() => (
        <SortableWorkspaceTab tabId="file-1" paneId="pane-1" index={0} title="Retained file">
          {({ ref, handleRef, dragHandleProps }) => (
            <div ref={ref}><button ref={handleRef} {...dragHandleProps}>Retained file</button></div>
          )}
        </SortableWorkspaceTab>
      )}
    </WorkspaceTabDnd>,
  );
  expect(markup).toContain('draggable="true"');
});

test("dragstart gives the OS an image at the pointer and exports only a move token", () => {
  const controller = createNativeWorkspaceTabDrag();
  const { transfer, images } = transferFixture();
  const image = {
    getBoundingClientRect: () => ({ left: 100, top: 40, width: 150, height: 35 }),
  } as HTMLElement;
  const token = beginNativeWorkspaceTabDrag(controller, source, {
    dataTransfer: transfer, clientX: 123, clientY: 51,
    preventDefault() { throw new Error("The authorized Tab must start dragging"); },
  }, image);
  expect(token).not.toBeNull();
  expect(transfer.effectAllowed).toBe("move");
  expect(transfer.types).toEqual([WORKSPACE_TAB_DRAG_TYPE]);
  expect(transfer.getData(WORKSPACE_TAB_DRAG_TYPE)).toBe(token!);
  expect(transfer.getData(WORKSPACE_TAB_DRAG_TYPE)).not.toContain(source.tabId);
  expect(images).toEqual([{ image, x: 23, y: 11 }]);
  // The lease records the same clamped measurement the ghost hangs from and the
  // Tab's own size, so a released Tab and the window it opens cannot disagree
  // about where it lands or what it grows out of (ADR-0125).
  expect(controller.current()?.grab).toEqual({ x: 23, y: 11, width: 150, height: 35 });
});

test("a grab beyond the Tab is clamped to it for both the ghost and the lease", () => {
  const controller = createNativeWorkspaceTabDrag();
  const { transfer, images } = transferFixture();
  const image = {
    getBoundingClientRect: () => ({ left: 100, top: 40, width: 150, height: 35 }),
  } as HTMLElement;
  beginNativeWorkspaceTabDrag(controller, source, {
    dataTransfer: transfer, clientX: 1000, clientY: 4,
    preventDefault() { throw new Error("The authorized Tab must start dragging"); },
  }, image);
  expect(images).toEqual([{ image, x: 150, y: 0 }]);
  expect(controller.current()?.grab).toEqual({ x: 150, y: 0, width: 150, height: 35 });
});

test("a refused drag leaves no lease even though the grab is measured first", () => {
  const controller = createNativeWorkspaceTabDrag(() => false);
  const { transfer, images } = transferFixture();
  let prevented = false;
  const token = beginNativeWorkspaceTabDrag(controller, source, {
    dataTransfer: transfer, clientX: 123, clientY: 51,
    preventDefault() { prevented = true; },
  }, { getBoundingClientRect: () => ({ left: 100, top: 40, width: 150, height: 35 }) } as HTMLElement);
  expect(token).toBeNull();
  expect(prevented).toBe(true);
  expect(images).toEqual([]);
  expect(controller.current()).toBeNull();
});

test("child-to-main document drop consumes once, so the trailing dragend cannot tear off again", () => {
  const controller = createNativeWorkspaceTabDrag();
  const token = controller.begin(source)!;
  const { transfer } = transferFixture();
  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, token);
  const targetDocument = surfaceFixture([
    { selector: "[data-workspace-pane-drop]", dataset: { workspacePaneDrop: "main-pane", workspacePaneIndex: "2" } },
  ]);
  const drop = dropFixture(transfer);
  const destination = destinationFixture();
  const tearOffs: string[] = [];

  expect(dropNativeWorkspaceTab(controller, drop, destination.actions, targetDocument)).toBe(true);
  expect(drop.prevented).toBe(true);
  expect(destination.moves).toEqual([["file-1", "main-pane", 2]]);
  expect(controller.current()).toBeNull();
  expect(dropNativeWorkspaceTab(controller, drop, destination.actions, targetDocument)).toBe(false);
  // WKWebView can still report no destination in its source document. The
  // owner lease, rather than that dropEffect, is the proof that the move ran.
  finishNativeWorkspaceTabDrag(controller, token, outside, viewport, (tabId) => tearOffs.push(tabId));
  expect(destination.moves).toHaveLength(1);
  expect(tearOffs).toEqual([]);
});

test("the receiving document chooses an exact Tab insertion before its overlapping split edge", () => {
  const controller = createNativeWorkspaceTabDrag();
  const { transfer } = transferFixture();
  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, controller.begin(source)!);
  const targetDocument = surfaceFixture([
    { selector: "[data-workspace-tab]", dataset: { workspaceTab: "other-tab", workspaceTabPane: "main-pane", workspaceTabIndex: "1" } },
    { selector: "[data-workspace-split-drop]", dataset: { workspaceSplitPane: "main-pane", workspaceSplitDirection: "up" } },
  ]);
  const destination = destinationFixture();
  expect(dropNativeWorkspaceTab(controller, dropFixture(transfer), destination.actions, targetDocument)).toBe(true);
  expect(destination.moves).toEqual([["file-1", "main-pane", 1]]);
  expect(destination.splits).toEqual([]);
});

test("drop respects the target document's split edge and macOS split-toggle chord", () => {
  const controller = createNativeWorkspaceTabDrag();
  const { transfer } = transferFixture();
  const targetDocument = surfaceFixture([
    { selector: "[data-workspace-split-drop]", dataset: { workspaceSplitPane: "main-pane", workspaceSplitDirection: "left" } },
  ]);
  const destination = destinationFixture();
  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, controller.begin(source)!);
  expect(dropNativeWorkspaceTab(controller, dropFixture(transfer), destination.actions, targetDocument, "MacIntel")).toBe(true);
  expect(destination.splits).toEqual([["file-1", "main-pane", "left"]]);

  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, controller.begin(source)!);
  const toggled = { ...dropFixture(transfer), shiftKey: true };
  expect(dropNativeWorkspaceTab(controller, toggled, destination.actions, targetDocument, "MacIntel")).toBe(true);
  expect(destination.moves).toEqual([["file-1", "main-pane", Number.MAX_SAFE_INTEGER]]);
});

test("a different Workspace with the same Tab identifiers cannot accept the gesture", () => {
  const owner = createNativeWorkspaceTabDrag();
  const unrelated = createNativeWorkspaceTabDrag();
  unrelated.begin(source);
  const { transfer } = transferFixture();
  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, owner.begin(source)!);
  const destination = destinationFixture();
  const targetDocument = surfaceFixture([
    { selector: "[data-workspace-pane-drop]", dataset: { workspacePaneDrop: "main-pane", workspacePaneIndex: "0" } },
  ]);
  const drop = dropFixture(transfer);
  expect(dropNativeWorkspaceTab(unrelated, drop, destination.actions, targetDocument)).toBe(false);
  expect(drop.prevented).toBe(false);
  expect(destination.moves).toEqual([]);
  expect(unrelated.current()).not.toBeNull();
  expect(owner.current()).not.toBeNull();
});

test("protected drag-over reads owner state without attempting to read the protected payload", () => {
  const controller = createNativeWorkspaceTabDrag();
  controller.begin(source);
  const transfer = {
    types: [WORKSPACE_TAB_DRAG_TYPE],
    getData() { throw new Error("Payload is protected before drop"); },
  };
  expect(activeNativeWorkspaceTabDrag(controller, transfer)?.source).toEqual(source);
  expect(activeNativeWorkspaceTabDrag(createNativeWorkspaceTabDrag(), transfer)).toBeNull();
});

test("closing or moving the source while dragging revokes drop as well as new drag admission", () => {
  let sourceStillOwned = true;
  const controller = createNativeWorkspaceTabDrag(() => sourceStillOwned);
  const token = controller.begin(source)!;
  const { transfer } = transferFixture();
  transfer.setData(WORKSPACE_TAB_DRAG_TYPE, token);
  sourceStillOwned = false;
  const targetDocument = surfaceFixture([
    { selector: "[data-workspace-pane-drop]", dataset: { workspacePaneDrop: "main-pane", workspacePaneIndex: "0" } },
  ]);
  const destination = destinationFixture();
  expect(dropNativeWorkspaceTab(controller, dropFixture(transfer), destination.actions, targetDocument)).toBe(false);
  expect(controller.current()).toBeNull();
  expect(controller.begin(source)).toBeNull();
  expect(destination.moves).toEqual([]);
});

test("an explicit cancel or Escape with the pointer held down cannot create another window", () => {
  const controller = createNativeWorkspaceTabDrag();
  const tearOffs: string[] = [];
  const tearOff = (tabId: string) => tearOffs.push(tabId);
  const canceled = controller.begin(source)!;
  controller.cancel(canceled);
  finishNativeWorkspaceTabDrag(controller, canceled, outside, viewport, tearOff);
  const held = controller.begin(source)!;
  finishNativeWorkspaceTabDrag(controller, held, { ...outside, buttons: 1 }, viewport, tearOff);
  const missingPosition = controller.begin(source)!;
  finishNativeWorkspaceTabDrag(controller, missingPosition, { ...outside, screenX: 0, screenY: 0 }, viewport, tearOff);
  expect(controller.current()).toBeNull();
  expect(tearOffs).toEqual([]);
});

test("one genuine unhandled outside release tears off once; an inside release leaves it in place", () => {
  const controller = createNativeWorkspaceTabDrag();
  const tearOffs: string[] = [];
  const tearOff = (tabId: string) => tearOffs.push(tabId);
  const inside = controller.begin(source)!;
  finishNativeWorkspaceTabDrag(controller, inside, { ...outside, clientX: 50 }, viewport, tearOff);
  expect(tearOffs).toEqual([]);
  const token = controller.begin(source)!;
  finishNativeWorkspaceTabDrag(controller, token, outside, viewport, tearOff);
  finishNativeWorkspaceTabDrag(controller, token, outside, viewport, tearOff);
  expect(tearOffs).toEqual(["file-1"]);
});

test("an unconsumed native drag delegates to the native pointer despite stale DOM end fields", () => {
  const controller = createNativeWorkspaceTabDrag();
  const browserTearOffs: string[] = [];
  const nativeEnds: Array<[string, unknown]> = [];
  const token = controller.begin(source, { x: 23, y: 11, width: 150, height: 35 })!;
  const staleEnd = {
    clientX: 0, clientY: 0, screenX: 0, screenY: 0, buttons: 1, dropEffect: "move",
  };
  finishNativeWorkspaceTabDrag(controller, token, staleEnd, viewport,
    (tabId) => browserTearOffs.push(tabId), (tabId, grab) => nativeEnds.push([tabId, grab]));
  // The release carries where the ghost hung, so the new window's first Tab
  // can land there rather than at a fixed offset (ADR-0125).
  expect(nativeEnds).toEqual([["file-1", { x: 23, y: 11, width: 150, height: 35 }]]);
  expect(browserTearOffs).toEqual([]);
  expect(controller.current()).toBeNull();
  finishNativeWorkspaceTabDrag(controller, token, staleEnd, viewport,
    (tabId) => browserTearOffs.push(tabId), (tabId, grab) => nativeEnds.push([tabId, grab]));
  expect(nativeEnds).toHaveLength(1);
});

test("a gesture begun without a measurable grab still releases, with no offset", () => {
  const controller = createNativeWorkspaceTabDrag();
  const nativeEnds: Array<[string, unknown]> = [];
  const token = controller.begin(source)!;
  finishNativeWorkspaceTabDrag(controller, token, outside, viewport, undefined,
    (tabId, grab) => nativeEnds.push([tabId, grab]));
  expect(nativeEnds).toEqual([["file-1", undefined]]);
});

test("a drop-consumed or Escape-canceled native gesture cannot ask the host to move again", () => {
  const controller = createNativeWorkspaceTabDrag();
  const nativeEnds: string[] = [];
  const consumed = controller.begin(source)!;
  controller.consume(consumed);
  finishNativeWorkspaceTabDrag(controller, consumed, outside, viewport, undefined,
    (tabId) => nativeEnds.push(tabId));
  const canceled = controller.begin(source)!;
  controller.cancel(canceled);
  finishNativeWorkspaceTabDrag(controller, canceled, outside, viewport, undefined,
    (tabId) => nativeEnds.push(tabId));
  expect(nativeEnds).toEqual([]);
});
