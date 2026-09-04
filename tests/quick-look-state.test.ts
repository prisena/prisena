import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { quickLookKey } from "../src/api/quickLookDecode";
import { mockOverview } from "../src/mockData";
import type { QuickLookAccount, QuickLookRequest } from "../src/types";
import {
  createInspectorWorkspaceState,
  inspectorWorkspaceReducer,
  type InspectorWorkspaceAction,
} from "../src/workbench/workspaceReducer";
import {
  getSessionState,
  getSessionTabState,
  getTabState,
  projectSessionState,
} from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";

/**
 * Where a picture's account lives, and for how long (ADR-0087).
 *
 * Two lifetimes meet here and the reducer is the only place that can keep them
 * apart. The account is the Session's: it is a projection of what this Session
 * retained, it is written once per key and it outlives every move inside the
 * Tab. The cap's expansion and the hovered node are the Tab's: they are reading
 * postures, they die with the Tab, and one of them fires on every pointer move,
 * which is why a no-op has to be a no-op rather than a fresh state object.
 */

const SESSION = "session-quick-look";
const REVISION = mockOverview.sourceRevision;
const TARGET: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const TARGET_KEY = quickLookKey(TARGET);
const TARGET_ALL: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const TARGET_ALL_KEY = quickLookKey(TARGET_ALL);
const ROW_GROUP: QuickLookRequest = {
  subject: { kind: "parquetRowGroup", rowGroup: 0 },
  detail: "folded",
};
const ROW_GROUP_KEY = quickLookKey(ROW_GROUP);

const account = await inspectorApi.getQuickLookAccount(
  mockOverview.sessionId,
  TARGET,
);

function opened(): InspectorWorkspaceState {
  return inspectorWorkspaceReducer(createInspectorWorkspaceState(), {
    type: "session/opened",
    placement: "current",
    session: {
      overview: { ...mockOverview, sessionId: SESSION },
      openedAt: "2026-09-02T09:00:00Z",
    },
  });
}

function reduce(
  state: InspectorWorkspaceState,
  ...actions: InspectorWorkspaceAction[]
): InspectorWorkspaceState {
  return actions.reduce(inspectorWorkspaceReducer, state);
}

function started(
  key: string,
  request: QuickLookRequest,
  requestId: string,
  targetRevision = REVISION,
): InspectorWorkspaceAction {
  return {
    type: "quick-look/started",
    sessionId: SESSION,
    targetRevision,
    key,
    requestId,
    request,
  };
}

function loaded(
  key: string,
  requestId: string,
  data: QuickLookAccount = account,
  targetRevision = REVISION,
): InspectorWorkspaceAction {
  return {
    type: "quick-look/loaded",
    sessionId: SESSION,
    targetRevision,
    key,
    requestId,
    account: data,
  };
}

describe("Quick Look Session state", () => {
  test("records the request in flight under the key the request minted", () => {
    const state = reduce(opened(), started(TARGET_KEY, TARGET, "quick-look-1"));
    const held = getSessionState(state, SESSION)?.quickLook[TARGET_KEY];

    expect(held).toEqual({
      requestId: "quick-look-1",
      request: TARGET,
      data: null,
      loading: true,
      error: null,
    });
  });

  test("holds a subject's two states of detail side by side", () => {
    // The elided picture must survive the un-elided one being asked for: a
    // refusal or a failure leaves the folded account as what the card draws,
    // and a Session that had overwritten it would have nothing to fall back to.
    const state = reduce(
      opened(),
      started(TARGET_KEY, TARGET, "quick-look-1"),
      loaded(TARGET_KEY, "quick-look-1"),
      started(TARGET_ALL_KEY, TARGET_ALL, "quick-look-2"),
    );
    const quickLook = getSessionState(state, SESSION)?.quickLook ?? {};

    expect(TARGET_ALL_KEY).not.toBe(TARGET_KEY);
    expect(quickLook[TARGET_KEY]?.data).toBe(account);
    expect(quickLook[TARGET_ALL_KEY]?.loading).toBe(true);
  });

  test("keeps one subject's account when another subject's lands", () => {
    // The map is the Session's whole reading of its own structure, so a
    // completion writes one entry and copies the rest. A reducer that replaced
    // the map would erase every picture the reader had already walked past,
    // and nothing would refetch them.
    const state = reduce(
      opened(),
      started(TARGET_KEY, TARGET, "quick-look-1"),
      loaded(TARGET_KEY, "quick-look-1"),
      started(ROW_GROUP_KEY, ROW_GROUP, "quick-look-2"),
    );
    const quickLook = getSessionState(state, SESSION)?.quickLook ?? {};

    expect(quickLook[TARGET_KEY]?.data).toBe(account);
    expect(quickLook[ROW_GROUP_KEY]?.loading).toBe(true);
    expect(Object.keys(quickLook)).toEqual([TARGET_KEY, ROW_GROUP_KEY]);
  });

  test("ignores a completion for a revision or a request the Session moved past", () => {
    const pending = reduce(opened(), started(TARGET_KEY, TARGET, "quick-look-1"));

    const staleRevision = inspectorWorkspaceReducer(
      pending,
      loaded(TARGET_KEY, "quick-look-1", account, "rev · other"),
    );
    expect(getSessionState(staleRevision, SESSION)?.quickLook[TARGET_KEY]?.data)
      .toBeNull();

    const staleRequest = inspectorWorkspaceReducer(
      pending,
      loaded(TARGET_KEY, "quick-look-0"),
    );
    expect(getSessionState(staleRequest, SESSION)?.quickLook[TARGET_KEY]?.data)
      .toBeNull();

    // ...and the one that matches both still lands.
    const settled = inspectorWorkspaceReducer(
      pending,
      loaded(TARGET_KEY, "quick-look-1"),
    );
    expect(getSessionState(settled, SESSION)?.quickLook[TARGET_KEY]).toEqual({
      requestId: "quick-look-1",
      request: TARGET,
      data: account,
      loading: false,
      error: null,
    });
  });

  test("states a failed projection as the account's own error, not as an absence", () => {
    const state = reduce(
      opened(),
      started(TARGET_KEY, TARGET, "quick-look-1"),
      {
        type: "quick-look/failed",
        sessionId: SESSION,
        targetRevision: REVISION,
        key: TARGET_KEY,
        requestId: "quick-look-1",
        error: "Quick Look subject is not owned by this Session",
      },
    );
    const held = getSessionState(state, SESSION)?.quickLook[TARGET_KEY];

    expect(held?.loading).toBe(false);
    expect(held?.data).toBeNull();
    expect(held?.error).toBe("Quick Look subject is not owned by this Session");

    // A failure that arrives twice does not reopen the request.
    const repeated = inspectorWorkspaceReducer(state, {
      type: "quick-look/failed",
      sessionId: SESSION,
      targetRevision: REVISION,
      key: TARGET_KEY,
      requestId: "quick-look-1",
      error: "a second reason",
    });
    expect(getSessionState(repeated, SESSION)?.quickLook[TARGET_KEY]?.error)
      .toBe("Quick Look subject is not owned by this Session");
  });

  test("remembers the choice against the subject's own folded key", () => {
    const first = inspectorWorkspaceReducer(opened(), {
      type: "quick-look/expand",
      tabId: SESSION,
      key: TARGET_KEY,
    });
    expect(getSessionTabState(first, SESSION)?.quickLookExpanded).toEqual([TARGET_KEY]);

    const again = inspectorWorkspaceReducer(first, {
      type: "quick-look/expand",
      tabId: SESSION,
      key: TARGET_KEY,
    });
    // The same state object, not an equal one: a second expansion is not a
    // transition, and admitting it would rerender the Workbench for nothing.
    expect(again).toBe(first);

    const second = inspectorWorkspaceReducer(first, {
      type: "quick-look/expand",
      tabId: SESSION,
      key: ROW_GROUP_KEY,
    });
    expect(getSessionTabState(second, SESSION)?.quickLookExpanded)
      .toEqual([TARGET_KEY, ROW_GROUP_KEY]);
  });

  test("points the Tab at one node, and refuses a hover that changes nothing", () => {
    const state = opened();
    expect(getSessionTabState(state, SESSION)?.quickLookHover).toBeNull();

    const hovered = inspectorWorkspaceReducer(state, {
      type: "quick-look/hover",
      tabId: SESSION,
      key: "row:rowGroup:4",
    });
    expect(getSessionTabState(hovered, SESSION)?.quickLookHover).toBe("row:rowGroup:4");
    expect(inspectorWorkspaceReducer(hovered, {
      type: "quick-look/hover",
      tabId: SESSION,
      key: "row:rowGroup:4",
    })).toBe(hovered);

    const cleared = inspectorWorkspaceReducer(hovered, {
      type: "quick-look/hover",
      tabId: SESSION,
      key: null,
    });
    expect(getSessionTabState(cleared, SESSION)?.quickLookHover).toBeNull();
    expect(inspectorWorkspaceReducer(cleared, {
      type: "quick-look/hover",
      tabId: SESSION,
      key: null,
    })).toBe(cleared);
  });

  test("hands the projection the same account map until one changes", () => {
    // `workspaceBindings` memoizes on identity, so a projection that rebuilt
    // the map on every read would make every Pane look changed on every render.
    const state = opened();
    const first = projectSessionState(state, SESSION);
    const second = projectSessionState(state, SESSION);

    expect(first?.data.quickLook).toBe(second?.data.quickLook);
    expect(first?.ui.quickLookExpanded).toBe(second?.ui.quickLookExpanded);
    expect(first?.data.quickLook).toEqual({});

    const filled = reduce(
      state,
      started(TARGET_KEY, TARGET, "quick-look-1"),
      loaded(TARGET_KEY, "quick-look-1"),
    );
    expect(projectSessionState(filled, SESSION)?.data.quickLook)
      .not.toBe(first?.data.quickLook ?? {});
    expect(projectSessionState(filled, SESSION)?.data.quickLook[TARGET_KEY]?.data)
      .toBe(account);
  });

  test("keeps two Sessions' pictures apart", () => {
    // The empty map is shared, so filling one Session's would fill every
    // Session's if the reducer ever wrote into it rather than beside it.
    const two = reduce(
      opened(),
      {
        type: "session/opened",
        placement: "current",
        session: {
          overview: { ...mockOverview, sessionId: "session-other" },
          openedAt: "2026-09-02T09:01:00Z",
        },
      },
      started(TARGET_KEY, TARGET, "quick-look-1"),
      loaded(TARGET_KEY, "quick-look-1"),
    );

    expect(getSessionState(two, SESSION)?.quickLook[TARGET_KEY]?.data).toBe(account);
    expect(getSessionState(two, "session-other")?.quickLook).toEqual({});
  });
});
