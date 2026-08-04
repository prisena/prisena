import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { mockOverview } from "../src/mockData";

describe("Workspace discovery browser adapter", () => {
  test("provides lazy opaque discovery and exact-revision activation semantics", async () => {
    const picked = await inspectorApi.pickWorkspaceRoot();
    expect(picked.canceled).toBe(false);
    expect(picked.root?.kind).toBe("localDirectory");
    if (!picked.root) throw new Error("Mock Workspace Root is required");

    const firstRootPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
    );
    const directory = firstRootPage.items.find((entry) => entry.kind === "directory");
    const primary = firstRootPage.items.find(
      (entry) => entry.kind === "parquetCandidate",
    );
    expect(directory?.entryId).not.toBe(directory?.relativeDisplayPath);
    expect(primary?.name).toBe(mockOverview.sourceName);
    if (!directory || !primary) throw new Error("Mock root entries are required");

    const childPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
      directory.entryId,
    );
    expect(childPage.parentEntryId).toBe(directory.entryId);
    expect(childPage.items.every(
      (entry) => entry.parentEntryId === directory.entryId,
    )).toBe(true);

    const refreshedRootPage = await inspectorApi.listWorkspaceEntries(
      picked.root.rootId,
    );
    expect(refreshedRootPage.generation).toBeGreaterThan(firstRootPage.generation);

    const existingPrimary = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      primary.entryId,
      "focusOrOpen",
    );
    expect(existingPrimary.kind).toBe("existing");
    if (existingPrimary.kind !== "existing") {
      throw new Error("Primary mock Session should already be open");
    }
    expect(existingPrimary.sessionIds).toContain(mockOverview.sessionId);
    expect(existingPrimary.sourceRevision).toBe(mockOverview.sourceRevision);

    const childCandidate = childPage.items.find(
      (entry) => entry.kind === "parquetCandidate",
    );
    if (!childCandidate) throw new Error("Mock child candidate is required");
    const firstOpen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
    );
    expect(firstOpen.kind).toBe("opened");
    if (firstOpen.kind !== "opened") throw new Error("Mock open is required");

    const exactFocus = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
    );
    expect(exactFocus).toEqual({
      kind: "existing",
      sessionIds: [firstOpen.overview.sessionId],
      sourceRevision: firstOpen.overview.sourceRevision,
    });

    const freshOpen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "fresh",
    );
    expect(freshOpen.kind).toBe("opened");
    if (freshOpen.kind === "opened") {
      expect(freshOpen.overview.sessionId).not.toBe(firstOpen.overview.sessionId);
      expect(freshOpen.overview.sourceRevision).toBe(firstOpen.overview.sourceRevision);
    }

    expect(await inspectorApi.removeWorkspaceRoot(picked.root.rootId)).toBe(true);
    await expect(inspectorApi.listWorkspaceEntries(picked.root.rootId)).rejects.toThrow(
      "not open",
    );

    // Removing discovery does not close revision-bound Inspection Sessions.
    await inspectorApi.pickWorkspaceRoot();
    const afterReopen = await inspectorApi.activateWorkspaceEntry(
      picked.root.rootId,
      childCandidate.entryId,
      "focusOrOpen",
    );
    expect(afterReopen.kind).toBe("existing");
  });
});
