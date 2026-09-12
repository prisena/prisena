import type { QuickLookRibbonHead } from "../../types";

/**
 * A Paimon target's lineage as the tree it is, read off the ribbon's own heads
 * (ADR-0128, owner review of 2026-09-12: "能看出具体的血缘关系").
 *
 * The ribbon is a row of heads in reading order; what it does not carry is
 * who refers to whom. For Paimon that is not a guess: one snapshot file names
 * its schema id, its base and delta manifest lists, and its index manifest, and
 * each of those lists names the artifacts the ribbon already holds as that
 * head's members. So the snapshot is the root, every other head is one of its
 * branches in the ribbon's own order, and a head's members are its leaves.
 *
 * `null` when the ribbon is not that shape — no heads, or a first head that is
 * not a snapshot — so the caller draws the shared row instead of a tree that
 * would claim a root the evidence never named.
 */
export interface PaimonLineageTree {
  root: QuickLookRibbonHead;
  branches: QuickLookRibbonHead[];
}

export function paimonLineageTree(
  ribbon: readonly QuickLookRibbonHead[] | null,
): PaimonLineageTree | null {
  if (ribbon === null || ribbon.length === 0) return null;
  const [root, ...branches] = ribbon;
  if (root.kind !== "snapshot") return null;
  return { root, branches };
}
