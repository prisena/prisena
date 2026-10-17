import { expect, test } from "bun:test";
import { InspectorWorkbench } from "../src/components/workbench/InspectorWorkbench";
import { FormatFrontendProvider, createCompleteFormatFrontendsForTest, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type { InspectionSessionBinding } from "../src/types";
import { idleGeneratorController } from "./generationFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, runExecution, sessionBinding } from "./sessionFixtures";
import { paneOf } from "./workbenchFixtures";

test("the pinned strip control unpins in place and never closes or activates its Run", async () => {
  const source = sessionBinding();
  const execution = runExecution({ runId: "run-3", displayOrdinal: 3, state: "canceled" });
  const calls: string[] = [];
  const actions = {
    ...noopWorkspaceActions(),
    setRunTabPinned(tabId: string, pinned: boolean) { calls.push(`${pinned ? "pin" : "unpin"}:${tabId}`); },
    async closeTab(tabId: string) { calls.push(`close:${tabId}`); },
    activateTab(_paneId: string, tabId: string) { calls.push(`activate:${tabId}`); },
  };
  const store = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
  const ui = (pinned: boolean) => {
    const route = { root: "run", view: "results", part: "rows" } as const;
    const session: InspectionSessionBinding = {
      ...source, route, runExecution: execution,
      tab: { ...source.tab, tabId: "run-tab", kind: "run", route, execution,
        runId: "run-3", displayOrdinal: 3, pinned },
    };
    const pane = paneOf(session);
    return <I18nProvider><FormatFrontendProvider store={store}><ThemeProvider>
      <InspectorWorkbench panes={[pane]} layout={{ kind: "pane", paneId: pane.id }} activePaneId={pane.id}
        workspaceRoot={null} rootSelectionInFlight={false} runningSessionIds={[]}
        error={null} errorCategory={null} generatorController={idleGeneratorController()} workspaceActions={actions} />
    </ThemeProvider></FormatFrontendProvider></I18nProvider>;
  };
  const dom = await mountReactDom(ui(true));
  try {
    const unpin = buttonNamed(dom.container, "Unpin Run 3");
    expect(unpin.querySelector(".codicon-pinned")).not.toBeNull();
    await dom.click(unpin);
    expect(calls).toEqual(["unpin:run-tab"]);
    await dom.update(ui(false));
    const close = dom.container.querySelector<HTMLButtonElement>(".workbench-tab__close")!;
    expect(close.getAttribute("aria-label")).toStartWith("Close Run 3");
    await dom.click(close);
    expect(calls).toEqual(["unpin:run-tab", "close:run-tab"]);
  } finally { await dom.dispose(); }
});
