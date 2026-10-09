import { describe, expect, test } from "bun:test";
import {
  LATTICE_COLUMN_GAP,
  LATTICE_COLUMN_MINIMUM,
  LATTICE_GAP,
  LATTICE_ROW,
  balanceLattice,
  latticeColumnCount,
  latticeColumnHeight,
  type LatticeColumn,
} from "../src/components/workbench/propertiesLattice";
import { stylesheet } from "./stylesheet";

interface Group {
  readonly name: string;
  readonly facts: readonly string[];
}

function groups(...sizes: number[]): Group[] {
  return sizes.map((size, group) => ({
    name: `g${group}`,
    facts: Array.from({ length: size }, (_, fact) => `g${group}.f${fact}`),
  }));
}

/** Each column's height as drawn, in pixels. */
function feet(packed: readonly LatticeColumn<Group>[]): number[] {
  return packed.map((column) => latticeColumnHeight(column));
}

/** Each column's groups by name, a continued one marked `+`. */
function names(packed: readonly LatticeColumn<Group>[]): string[][] {
  return packed.map((column) => column.map((segment) => `${segment.group.name}${segment.continued ? "+" : ""}`));
}

/** A small deterministic generator, so the property checks are repeatable. */
function random(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state * 1_664_525 + 1_013_904_223) >>> 0;
    return state / 2 ** 32;
  };
}

describe("the Properties list's column count", () => {
  test("fits as many columns of the minimum width as the width holds, and one before measuring", () => {
    expect(latticeColumnCount(0)).toBe(1);
    expect(latticeColumnCount(Number.NaN)).toBe(1);
    expect(latticeColumnCount(575)).toBe(1);
    expect(latticeColumnCount(576)).toBe(2);
    expect(latticeColumnCount(1200)).toBe(4);
    expect(latticeColumnCount(1200, 400, 0)).toBe(3);
  });
});

describe("the Properties list's packing", () => {
  test("packs nothing into no columns", () => {
    expect(balanceLattice([], 4)).toEqual([]);
  });

  test("keeps every group whole and in order in one column, as docked in a side bar", () => {
    const packed = balanceLattice(groups(6, 3, 3, 4, 12), 1);
    expect(names(packed)).toEqual([["g0", "g1", "g2", "g3", "g4"]]);
    // A gap sets each group apart from the one above it.
    expect(feet(packed)).toEqual([LATTICE_ROW * 33 + LATTICE_GAP * 4]);
  });

  test("balances a file's groups so the columns end within about two rows of one another", () => {
    // The demo file's Source, Format, Storage, Encoding and indexes and Open
    // account: side by side they stood 7, 4, 4, 5 and 13 rows tall.
    const packed = balanceLattice(groups(6, 3, 3, 4, 12), 3);
    expect(names(packed)).toEqual([["g0", "g1"], ["g2", "g3", "g4"], ["g4+"]]);
    const heights = feet(packed);
    expect(Math.max(...heights) - Math.min(...heights)).toBeLessThanOrEqual(LATTICE_ROW * 2 + LATTICE_GAP);
    // A panel several columns wider does not scatter them one to a column.
    expect(balanceLattice(groups(6, 3, 3, 4, 12), 6)).toEqual(packed);
  });

  test("gives each group a column of its own where the width allows it", () => {
    // A physical Page's identity, physical layout, row evidence and inline
    // preview.
    const packed = balanceLattice(groups(5, 5, 5, 2), 4);
    expect(names(packed)).toEqual([["g0"], ["g1"], ["g2"], ["g3"]]);
  });

  test("uses fewer columns than it is given, rather than one tall column or broken groups", () => {
    expect(names(balanceLattice(groups(1, 1), 6))).toEqual([["g0"], ["g1"]]);
    // Two columns of whole groups beat one column twice as tall, and beat a
    // break that leaves one fact alone at the top of a column.
    expect(names(balanceLattice(groups(5, 5, 5, 2), 2))).toEqual([["g0", "g1"], ["g2", "g3"]]);
  });

  test("breaks a long group at most once", () => {
    // An Introspect page's identity, header and stored payload.
    for (const columns of [2, 3, 4, 5]) {
      const packed = balanceLattice(groups(5, 12, 5), columns);
      expect(packed.flat().filter((segment) => segment.group.name === "g1")).toHaveLength(2);
    }
  });

  test("never ends a column on a head, never breaks a short group and reads in order", () => {
    const next = random(544);
    for (let trial = 0; trial < 300; trial += 1) {
      const list = groups(...Array.from({ length: 1 + Math.floor(next() * 9) }, () => Math.floor(next() * 14)));
      const columns = 1 + Math.floor(next() * 6);
      const packed = balanceLattice(list, columns);
      expect(packed.length).toBeLessThanOrEqual(columns);
      expect(packed.length).toBeGreaterThan(0);

      const read: string[] = [];
      for (const column of packed) {
        column.forEach((segment, index) => {
          // A continued head only ever opens a column.
          if (segment.continued) expect(index).toBe(0);
          // A head is followed by a fact in its column unless its group is empty.
          if (segment.group.facts.length > 0) expect(segment.facts.length).toBeGreaterThan(0);
          read.push(...segment.facts.map(({ fact }) => fact));
        });
      }
      // Every fact once, in reading order.
      expect(read).toEqual(list.flatMap((group) => group.facts));

      for (const group of list) {
        const pieces = packed.flat().filter((segment) => segment.group === group);
        expect(pieces[0]!.continued).toBe(false);
        // A group of two facts or fewer never breaks.
        if (group.facts.length <= 2) expect(pieces).toHaveLength(1);
        // A break never strands a head over a single fact at a column's foot.
        if (pieces.length > 1) expect(pieces[0]!.facts.length).toBeGreaterThanOrEqual(2);
        // Facts keep their positions in the group.
        expect(pieces.flatMap((segment) => segment.facts.map(({ index }) => index)))
          .toEqual(group.facts.map((_, index) => index));
      }
    }
  });
});

describe("the Properties list's sheet", () => {
  /** The declarations of the one rule written for exactly this selector. */
  const rule = (selector: string) => {
    const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return stylesheet.match(new RegExp(`\\n${escaped} \\{([^}]*)\\}`))?.[1] ?? "";
  };

  test("draws the rows, gaps and columns the packing measures", () => {
    const root = rule(".properties-tool-view");
    expect(root).toContain(`--properties-slot: ${LATTICE_ROW}px;`);
    expect(root).toContain(`--properties-group-gap: ${LATTICE_GAP}px;`);
    expect(root).toContain(`--properties-column-gap: ${LATTICE_COLUMN_GAP}px;`);
    expect(rule(".properties-tool-view .properties-tool__list"))
      .toContain(`grid-template-columns: repeat(var(--properties-columns, 1), minmax(0, ${LATTICE_COLUMN_MINIMUM * 1.6}px));`);
    // Each group stands apart from the one above it in its column.
    expect(rule(".properties-tool-view .properties-tool__column")).toContain("gap: var(--properties-group-gap);");
    for (const part of ["head", "fact"]) {
      expect(rule(`.properties-tool-view .properties-tool__${part}`)).toContain("min-height: var(--properties-slot);");
    }
  });

  test("draws a group as a listing in its level's colour, with no rules", () => {
    expect(rule(".properties-tool-view .properties-tool__head")).toContain("background: color-mix(in srgb, var(--properties-tone) 16%, transparent);");
    expect(rule(".properties-tool-view .properties-tool__fact.is-band")).toContain("background: color-mix(in srgb, var(--properties-tone) 7%, transparent);");
    for (const part of ["head", "fact", "group", "column"]) {
      const declarations = rule(`.properties-tool-view .properties-tool__${part}`);
      expect(declarations).not.toBe("");
      expect(declarations).not.toMatch(/(^|;)\s*border(-[a-z-]+)?\s*:/);
    }
  });

  test("keeps every fact to one row, a long reading ending in an ellipsis and a path cut in its middle", () => {
    // ADR-0175: a row never grows to hold its reading, so the packing's
    // one-row-per-fact measure holds; the row's tooltip carries the words.
    const value = rule(".properties-tool-view .properties-tool__value");
    expect(value).toContain("white-space: nowrap;");
    expect(value).toContain("text-overflow: ellipsis;");
    expect(rule(".properties-tool-view .properties-tool__value:has(code)")).toBe("");
    expect(rule(".path-text__head")).toContain("flex: 0 1 auto;");
    expect(rule(".path-text__tail")).toContain("flex: 0 0 auto;");
    expect(rule(".path-text__tail")).toContain("max-width: calc(100% - 2ch);");
    // The subject line wraps its tags under the name rather than squeezing it.
    expect(rule(".properties-tool-view .properties-tool__identity")).toContain("flex-wrap: wrap;");
    expect(rule(".properties-tool-view .properties-tool__status")).toContain("flex-wrap: wrap;");
  });
});
