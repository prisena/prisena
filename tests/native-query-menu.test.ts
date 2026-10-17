import { describe, expect, test } from "bun:test";
import type { QueryMenuCommand, QueryMenuStateRequest } from "../src/generated/wire/types";
import {
  NATIVE_MENU_QUERY_EVENT,
  connectNativeQueryMenu,
  createQueryMenuStateClient,
  deliverQueryMenuCommand,
  subscribeQueryMenuCommands,
} from "../src/nativeQueryMenu";
import { nativeMenuHarness } from "./nativeMenuFixtures";

describe("native Query menu adapter", () => {
  test("hands each command to its Workspace owner only, with the Editor Window that was frontmost", async () => {
    const menu = nativeMenuHarness();
    const delivered: [string, QueryMenuCommand, string | null][] = [];
    for (const owner of ["workspace-a", "workspace-b"]) {
      await connectNativeQueryMenu((command, presentingWindow) => {
        delivered.push([owner, command, presentingWindow]);
      }, menu.listen, owner);
    }
    menu.emitTo("workspace-b", NATIVE_MENU_QUERY_EVENT, { command: "run" });
    menu.emitTo("workspace-a", NATIVE_MENU_QUERY_EVENT, { command: "plan", presentingWindow: "prisena-editor-2" });
    expect(delivered).toEqual([
      ["workspace-b", "run", null],
      ["workspace-a", "plan", "prisena-editor-2"],
    ]);
    expect(menu.subscriptions.map(({ event, options }) => [event, options])).toEqual([
      [NATIVE_MENU_QUERY_EVENT, { target: { kind: "WebviewWindow", label: "workspace-a" } }],
      [NATIVE_MENU_QUERY_EVENT, { target: { kind: "WebviewWindow", label: "workspace-b" } }],
    ]);
  });

  test("drops a payload its generated validator refuses rather than acting in some window", async () => {
    const menu = nativeMenuHarness();
    const delivered: QueryMenuCommand[] = [];
    await connectNativeQueryMenu((command) => { delivered.push(command); }, menu.listen, "main");
    for (const payload of [
      null, undefined, "run", {}, { command: "find" }, { command: "Run" },
      { command: "run", presentingWindow: "" }, { command: "run", presentingWindow: "editor a" },
      { command: "run", other: true },
    ]) menu.emitTo("main", NATIVE_MENU_QUERY_EVENT, payload);
    expect(delivered).toEqual([]);
  });

  test("a delivered command reaches this realm's Workbench until it unsubscribes", () => {
    const received: QueryMenuCommand[] = [];
    const unsubscribe = subscribeQueryMenuCommands((command) => { received.push(command); });
    deliverQueryMenuCommand("editSql");
    unsubscribe();
    deliverQueryMenuCommand("useRunSql");
    expect(received).toEqual(["editSql"]);
  });
});

describe("the owner's report of the Query menu's entries", () => {
  function client() {
    const sent: QueryMenuStateRequest[] = [];
    const replies: Array<{ resolve(): void; reject(): void }> = [];
    const state = createQueryMenuStateClient((request) => new Promise<void>((resolve, reject) => {
      sent.push(request);
      replies.push({ resolve, reject: () => reject(new Error("refused")) });
    }));
    const settle = async () => { for (let turn = 0; turn < 10; turn++) await Promise.resolve(); };
    return { state, sent, replies, settle };
  }

  test("sends a changed report once, holding later ones until the one in flight is answered", async () => {
    const c = client();
    c.state.update(["run"]);
    c.state.update(["cancelRun", "editSql"]);
    c.state.update(["results", "plan", "editSql"]);
    expect(c.sent).toEqual([{ enabled: ["run"] }]);
    c.replies[0].resolve();
    await c.settle();
    // Only the latest waiting report follows.
    expect(c.sent).toEqual([{ enabled: ["run"] }, { enabled: ["results", "plan", "editSql"] }]);
    c.replies[1].resolve();
    await c.settle();
    c.state.update(["results", "plan", "editSql"]);
    await c.settle();
    expect(c.sent).toHaveLength(2);
  });

  test("sends a refused report again with the next update", async () => {
    const c = client();
    c.state.update([]);
    c.replies[0].reject();
    await c.settle();
    c.state.update([]);
    await c.settle();
    expect(c.sent).toEqual([{ enabled: [] }, { enabled: [] }]);
  });
});
