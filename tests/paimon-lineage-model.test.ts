import { describe, expect, test } from "bun:test";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import { paimonLineageTree } from "../src/components/paimon/paimonLineageModel";
import { RibbonHeadChip } from "../src/components/quicklook/QuickLookRibbon";
import {
  ribbonMemberNodeKey,
  ribbonNodeKey,
  withinHead,
} from "../src/components/quicklook/quickLookModel";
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

describe("what a pointer crossing costs the lineage", () => {
  const ribbon = target.ribbon!;
  const withMembers = ribbon.find((head) => head.members.length > 0)!;
  const sibling = ribbon.find((head) => head !== withMembers)!;

  test("a chip is handed only the part of the active key that names it", () => {
    // The lineage subscribes to the IMMEDIATE pointer (ADR-0129), so it
    // re-renders on every cell the pointer crosses in the matrix beside it.
    // Narrowing is what keeps that re-render from reaching every chip.
    const head = ribbonNodeKey(withMembers);
    const member = ribbonMemberNodeKey(withMembers, withMembers.members[0]);
    expect(withinHead(head, withMembers)).toBe(head);
    expect(withinHead(member, withMembers)).toBe(member);
    expect(withinHead(member, sibling)).toBeNull();
    expect(withinHead(ribbonNodeKey(sibling), withMembers)).toBeNull();
  });

  test("says nothing for a key of some other kind, or for no key at all", () => {
    expect(withinHead(null, withMembers)).toBeNull();
    // A cell, a row head and a column head are the other three grammars a
    // picture's delegated pointer mints; none of them names a ribbon head.
    expect(withinHead("partition:p-0|bucket:0", withMembers)).toBeNull();
    expect(withinHead("column:bucket:0", withMembers)).toBeNull();
    // A head whose key merely begins with another's is a different head.
    expect(withinHead(`${ribbonNodeKey(withMembers)}x`, withMembers)).toBeNull();
  });

  test("the head chip is memoised, so that narrowing buys something", () => {
    // Both halves of the bargain: the caller narrows the key and hands one
    // stable `between` element, and the chip holds its last render when
    // neither changed. Whether the DOM then stays untouched is measured in the
    // Browser Mock — these tests render to a string and have no observer.
    expect((RibbonHeadChip as unknown as { $$typeof: symbol }).$$typeof)
      .toBe(Symbol.for("react.memo"));
  });
});
