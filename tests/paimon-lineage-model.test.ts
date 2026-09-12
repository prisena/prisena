import { describe, expect, test } from "bun:test";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import { paimonLineageTree } from "../src/components/paimon/paimonLineageModel";
import { mockPaimonOverview } from "../src/mockData";

const target = normalizeQuickLookAccount(
  browserPaimonQuickLookAccount(mockPaimonOverview, { subject: { kind: "target" }, detail: "folded" }),
);

describe("paimonLineageTree", () => {
  test("roots the target's ribbon at its snapshot and makes every other head a branch, in order", () => {
    const tree = paimonLineageTree(target.ribbon);
    expect(tree).not.toBeNull();
    expect(tree!.root.kind).toBe("snapshot");
    expect(tree!.branches.map((head) => head.key)).toEqual(target.ribbon!.slice(1).map((head) => head.key));
    expect(tree!.branches.map((head) => head.kind)).toEqual(["schema", "manifestList", "manifestList", "indexManifest"]);
  });

  test("declares no tree for an absent, empty or unrooted ribbon", () => {
    expect(paimonLineageTree(null)).toBeNull();
    expect(paimonLineageTree([])).toBeNull();
    const [, ...unrooted] = target.ribbon!;
    expect(paimonLineageTree(unrooted)).toBeNull();
  });
});
