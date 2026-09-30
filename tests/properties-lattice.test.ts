import { describe, expect, test } from "bun:test";
import {
  balanceLattice,
  latticeColumnCount,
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

/** Each column's height in rows: a head and its facts per segment. */
function feet(packed: readonly LatticeColumn<Group>[]): number[] {
  return packed.map((column) => column.reduce((rows, segment) => rows + 1 + segment.facts.length, 0));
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
    expect(latticeColumnCount(0, 280, 16)).toBe(1);
    expect(latticeColumnCount(Number.NaN, 280, 16)).toBe(1);
    expect(latticeColumnCount(575, 280, 16)).toBe(1);
    expect(latticeColumnCount(576, 280, 16)).toBe(2);
    expect(latticeColumnCount(1200, 280, 16)).toBe(4);
  });
});

describe("the Properties list's packing", () => {
  test("packs nothing into no columns", () => {
    expect(balanceLattice([], 4)).toEqual([]);
  });

  test("keeps every group whole and in order in one column, as docked in a side bar", () => {
    const list = groups(6, 3, 3, 4, 12);
    const [column, ...rest] = balanceLattice(list, 1);
    expect(rest).toEqual([]);
    expect(column!.map((segment) => [segment.group.name, segment.continued, segment.row, segment.facts.length]))
      .toEqual([["g0", false, 0, 6], ["g1", false, 7, 3], ["g2", false, 11, 3], ["g3", false, 15, 4], ["g4", false, 20, 12]]);
  });

  test("balances a file's groups so the columns end within a row of one another", () => {
    // The demo file's Source, Format, Storage, Encoding and indexes and Open
    // account: side by side they stood 7, 4, 4, 5 and 13 rows tall.
    const packed = balanceLattice(groups(6, 3, 3, 4, 12), 3);
    expect(feet(packed)).toEqual([11, 12, 11]);
    // Only the longest group breaks, once, under a continued head.
    const continued = packed.flat().filter((segment) => segment.continued);
    expect(continued.map((segment) => segment.group.name)).toEqual(["g4"]);
  });

  test("gives each group a column of its own where the width allows it", () => {
    // A physical Page's identity, physical layout, row evidence and inline
    // preview.
    const packed = balanceLattice(groups(5, 5, 5, 2), 4);
    expect(packed.map((column) => column.map((segment) => segment.group.name))).toEqual([["g0"], ["g1"], ["g2"], ["g3"]]);
    expect(feet(packed)).toEqual([6, 6, 6, 3]);
  });

  test("uses fewer columns than it is given where more would only break groups", () => {
    const packed = balanceLattice(groups(1, 1), 6);
    expect(packed.map((column) => column.map((segment) => segment.group.name))).toEqual([["g0"], ["g1"]]);
    expect(packed.flat().some((segment) => segment.continued)).toBe(false);
  });

  test("never ends a column on a head, never breaks a short group and reads in order", () => {
    const next = random(544);
    for (let trial = 0; trial < 400; trial += 1) {
      const list = groups(...Array.from({ length: 1 + Math.floor(next() * 9) }, () => Math.floor(next() * 14)));
      const columns = 1 + Math.floor(next() * 6);
      const packed = balanceLattice(list, columns);
      expect(packed.length).toBeLessThanOrEqual(columns);
      expect(packed.length).toBeGreaterThan(0);

      const read: string[] = [];
      for (const column of packed) {
        let row = 0;
        column.forEach((segment, index) => {
          // Each segment sits where the ones above it end.
          expect(segment.row).toBe(row);
          row += 1 + segment.facts.length;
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

  test("lays every column, group and group's facts on one grid of rows", () => {
    // A row is as tall in every column, so the columns end together even
    // where a reading wraps.
    expect(rule(".properties-tool-view .properties-tool__list")).toContain("grid-template-rows: repeat(var(--properties-rows, 1), minmax(var(--properties-slot), auto));");
    for (const part of ["column", "group", "facts"]) {
      expect(rule(`.properties-tool-view .properties-tool__${part}`)).toContain("grid-template-rows: subgrid;");
    }
  });

  test("draws a group as a listing in its level's colour, with no rules", () => {
    expect(rule(".properties-tool-view .properties-tool__head")).toContain("background: color-mix(in srgb, var(--properties-tone) 16%, transparent);");
    expect(rule(".properties-tool-view .properties-tool__fact.is-band")).toContain("background: color-mix(in srgb, var(--properties-tone) 7%, transparent);");
    for (const part of ["head", "fact", "group", "column"]) {
      const declarations = rule(`.properties-tool-view .properties-tool__${part}`);
      expect(declarations).not.toBe("");
      expect(declarations).not.toContain("border");
    }
  });

  test("wraps an identifier rather than clipping it", () => {
    expect(rule(".properties-tool-view .properties-tool__value:has(code)")).toContain("white-space: normal;");
    expect(rule(".properties-tool-view .properties-tool__value code")).toContain("overflow-wrap: anywhere;");
  });
});
