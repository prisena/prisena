import { describe, expect, test } from "bun:test";
import { memberOpenSeam } from "../src/workbench/useWorkspaceSources";
import type { FileOverview } from "../src/types";

/**
 * Which command opens a table member as its own Target.
 *
 * A source-level contract because the failure it guards is invisible from the
 * page: the button renders, the reader clicks it, and the mock refuses with
 * "not a Paimon table" — or the native seam refuses the reference — because the
 * *routing* named one format and forgot the rest. Delta and Hudi shipped that
 * way; only Iceberg had been listed.
 */
describe("table member open seam", () => {
  test("keeps Paimon on its own command and every other table on the shared one", () => {
    expect(memberOpenSeam("paimonTable")).toBe("paimonDataFile");
    for (const kind of ["icebergTable", "deltaTable", "hudiTable"] as const) {
      expect(memberOpenSeam(kind)).toBe("tableMember");
    }
  });

  test("covers every target kind that can hold a member", () => {
    // A new table format must decide this deliberately rather than inherit
    // whichever branch the ternary happened to end on.
    const tableKinds: FileOverview["targetKind"][] = [
      "paimonTable",
      "icebergTable",
      "deltaTable",
      "hudiTable",
    ];
    for (const kind of tableKinds) {
      expect(["paimonDataFile", "tableMember"]).toContain(memberOpenSeam(kind));
    }
    // An unopened Session has no seam to choose, and must not silently take
    // Paimon's.
    expect(memberOpenSeam(undefined)).toBe("tableMember");
  });
});
