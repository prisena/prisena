import { expect, test } from "bun:test";
import { workspaceSourcePlan } from "../src/api/localSourceSelection";
import type { WorkspaceEntry } from "../src/types";

const directory: WorkspaceEntry = {
  entryId: "table-entry", name: "table", relativeDisplayPath: "table", structuralKind: "directory",
  recognition: { status: "candidate", targetKind: "parquet" },
};

test("synthetic directory targets use whole-root or explicit metadata actions and never early focus", () => {
  expect(workspaceSourcePlan("root", directory, { targetShape: "directory", picker: "directory" })).toEqual({
    kind: "direct", mayFocus: false, selection: { kind: "tableRoot", rootId: "root", entryId: "table-entry" },
  });
  expect(workspaceSourcePlan("root", directory, { targetShape: "directory", picker: "tableWithMetadata" })).toEqual({ kind: "metadataPicker" });
});

test("ordinary files retain focus semantics and cannot be silently upgraded to a table root", () => {
  const file = { ...directory, structuralKind: "file" } as const;
  expect(workspaceSourcePlan("root", file, { targetShape: "file", picker: "file" })).toEqual({
    kind: "direct", mayFocus: true, selection: { kind: "standaloneFile", rootId: "root", entryId: "table-entry" },
  });
  expect(() => workspaceSourcePlan("root", file, { targetShape: "directory", picker: "tableWithMetadata" })).toThrow();
  expect(() => workspaceSourcePlan("root", directory, { targetShape: "file", picker: "file" })).toThrow();
});
