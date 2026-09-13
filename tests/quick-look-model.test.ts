import { describe, expect, test } from "bun:test";
import { quickLookKey } from "../src/api/quickLookDecode";
import {
  EMPTY_LOAD,
  QUICK_LOOK_COLUMN_EXPANDED_CAP,
  QUICK_LOOK_COLUMN_FLOOR,
  QUICK_LOOK_FALLBACK_RAMP,
  QUICK_LOOK_LUT_STEPS,
  axisMembers,
  buildQuickLookLut,
  cellCrossings,
  cellIndex,
  cellKey,
  columnNodeKey,
  declaredValue,
  declaresMetric,
  drawnQuickLookSubject,
  expectedLoad,
  fillAt,
  headCrossings,
  headMembers,
  loadValue,
  nestedSegments,
  quickLookColumnTracks,
  quickLookFilteredSubject,
  quickLookInfoParagraphs,
  lutGradient,
  evenShare,
  QUICK_LOOK_EVEN_POSITION,
  shareLine,
  sharePosition,
  shareRatio,
  spanFactor,
  quickLookFold,
  quickLookMaxima,
  quickLookTotals,
  readQuickLookRamp,
  rowNodeKey,
  share,
  subjectLabel,
  sumLoads,
  twinRows,
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { createFormatters } from "../src/format";
import { en } from "../src/i18n/en";
import type {
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookLoad,
} from "../src/types";

/**
 * The arithmetic and the colour behind one picture (ADR-0087).
 *
 * Everything asserted here is something a reader would otherwise have to check
 * by looking at a matrix and believing it. A margin that summed the wrong axis,
 * a zero painted as the ramp's first step, or a cap that also cut the totals
 * would all draw a picture that looks exactly as correct as a right one.
 */

function load(
  bytes: number,
  records: number | null,
  leaves: number,
  deleteRecords: number | null = null,
): QuickLookLoad {
  return { bytes, records, deleteRecords, leaves };
}

function head(
  key: string,
  label: string,
  value: QuickLookLoad,
  folded: number | null = null,
): QuickLookHead {
  return { key, label, short: label, load: value, identity: null, folded };
}

function cell(row: number, column: number, value: QuickLookLoad): QuickLookCell {
  return { row, column, load: value, identity: null, flags: [] };
}

/** The catalog as the card reads it, for the one reading that prints words. */
const t: QuickLookTranslate = (key, params) => {
  const template: string = en[key];
  if (params === undefined) return template;
  let text = template;
  for (const [name, value] of Object.entries(params)) {
    text = text.replaceAll(`{${name}}`, String(value));
  }
  return text;
};
const formats = createFormatters("en");

function account(overrides: Partial<QuickLookAccount> = {}): QuickLookAccount {
  return {
    subject: { kind: "target" },
    detail: "folded",
    rowKind: "rowGroup",
    columnKind: "column",
    rowsNative: true,
    columnsNative: true,
    leafKind: "page",
    recordWord: "values",
    rows: [
      head("row:0", "#0", load(300, 30, 3)),
      head("row:1", "#1", load(100, 10, 1)),
    ],
    columns: [
      head("column:0", "vendor_id", load(250, 25, 2)),
      head("column:1", "fare", load(150, 15, 2)),
    ],
    cells: [
      cell(0, 0, load(200, 20, 2)),
      cell(0, 1, load(100, 10, 1)),
      cell(1, 0, load(50, 5, 0)),
      cell(1, 1, load(50, 5, 1)),
    ],
    ribbon: null,
    coverage: { kind: "complete", leaves: 4 },
    provenance: "accountDerived",
    notes: [],
    ...overrides,
  };
}

describe("Quick Look totals", () => {
  test("keeps a reading null only when nothing declared one", () => {
    // An ORC Stream states bytes and never a record count, so a Column of
    // Streams has none either — but a bucket where one file declares deletions
    // and three declare none has exactly those deletions, and folding that to
    // null would hide the only reading in the row that mattered.
    expect(sumLoads([load(10, null, 1), load(20, null, 2)]))
      .toEqual({ bytes: 30, records: null, deleteRecords: null, leaves: 3 });
    // One member that declared no count makes the total unknown, not seven.
    expect(sumLoads([load(10, null, 1), load(20, 7, 2)]))
      .toEqual({ bytes: 30, records: null, deleteRecords: null, leaves: 3 });
    expect(sumLoads([load(10, 1, 1, null), load(20, 2, 2, 5)]))
      .toEqual({ bytes: 30, records: 3, deleteRecords: null, leaves: 3 });
    expect(sumLoads([load(10, 1, 1, 4), load(20, 2, 2, 5)]))
      .toEqual({ bytes: 30, records: 3, deleteRecords: 9, leaves: 3 });
    // An empty sum declares no such reading, which is not the same as a
    // contributor declaring none — and it is exactly the module's own zero.
    expect(sumLoads([])).toEqual(EMPTY_LOAD);
    // The sum of nothing is a known zero, as the native `LoadSum` starts.
    expect(EMPTY_LOAD)
      .toEqual({ bytes: 0, records: 0, deleteRecords: 0, leaves: 0 });
  });

  test("reads each margin off the head that declared it, and totals the rows", () => {
    // A Parquet Row Group's bytes ARE its Column Chunks' bytes, but its rows
    // are not their values — every chunk holds the same rows — so a margin that
    // summed the cells would multiply the file's records by its column count.
    const totals = quickLookTotals(account());

    expect(totals.rows.map((item) => item.bytes)).toEqual([300, 100]);
    expect(totals.columns.map((item) => item.bytes)).toEqual([250, 150]);
    // The grand total sums the rows, because rows are the axis that partitions
    // the subject.
    expect(totals.all).toEqual({ bytes: 400, records: 40, deleteRecords: null, leaves: 4 });
  });

  test("keeps the margins' maxima for the bars on the chosen metric", () => {
    const drawn = account();
    const totals = quickLookTotals(drawn);

    expect(quickLookMaxima(drawn, totals, "bytes"))
      .toEqual({ cell: 200, row: 300, column: 250 });
    expect(quickLookMaxima(drawn, totals, "leaves"))
      .toEqual({ cell: 2, row: 3, column: 2 });
    expect(loadValue(load(9, null, 1), "records")).toBe(0);
  });

  test("says when a metric no layer declared would draw an empty picture", () => {
    expect(declaresMetric(account(), "records")).toBe(true);
    const streams = account({
      rows: [head("row:0", "#0", load(300, null, 3))],
      cells: [cell(0, 0, load(200, null, 2))],
    });
    expect(declaresMetric(streams, "records")).toBe(false);
    expect(declaresMetric(streams, "bytes")).toBe(true);
  });

  test("indexes cells by their axis positions and heads by their own keys", () => {
    const drawn = account();
    const cells = cellIndex(drawn);

    expect(cells.get("0|1")?.load.bytes).toBe(100);
    expect(cells.size).toBe(4);
    // Axis-prefixed, because nothing stops an account minting the same key on
    // both axes, and two nodes sharing a hover key is two marks lighting up.
    expect(rowNodeKey(drawn.rows[0])).toBe("row:row:0");
    expect(columnNodeKey(drawn.columns[0])).toBe("column:column:0");
    expect(cellKey(drawn.rows[0], drawn.columns[1])).toBe("row:0|column:1");
  });
});

describe("Quick Look colour against the even share", () => {
  test("reads every cell of an evenly spread layer as even, not as the heaviest", () => {
    // The old reading normalised against the largest cell, so a layer whose
    // cells all weigh the same drew red everywhere: every cell was the
    // heaviest. Against the even share they all sit at the even mark.
    const flat = account({
      cells: [
        cell(0, 0, load(100, 10, 1)),
        cell(0, 1, load(100, 10, 1)),
        cell(1, 0, load(100, 10, 1)),
        cell(1, 1, load(100, 10, 1)),
      ],
    });
    const even = evenShare(flat, "bytes");
    expect(even).toBe(100);
    for (const one of flat.cells) {
      expect(sharePosition(loadValue(one.load, "bytes"), even, "4x")).toBe(QUICK_LOOK_EVEN_POSITION);
    }
  });

  test("puts zero load nowhere on the ramp rather than at its low end", () => {
    // A cell with no bytes and a cell with a quarter of its share are
    // different readings; painting both green is how an empty bucket came to
    // look like a healthy one.
    expect(sharePosition(0, 100, "4x")).toBeNull();
    expect(sharePosition(-1, 100, "4x")).toBeNull();
    expect(sharePosition(10, null, "4x")).toBeNull();
    expect(sharePosition(10, 0, "4x")).toBeNull();
  });

  test("reads the ratio in doublings, clamped to the span", () => {
    // Span 4×: a quarter of the share is the low end, four times it the high
    // end, and each doubling is the same distance on either side of even.
    expect(sharePosition(25, 100, "4x")).toBe(0);
    expect(sharePosition(50, 100, "4x")).toBeCloseTo(QUICK_LOOK_EVEN_POSITION / 2, 10);
    expect(sharePosition(100, 100, "4x")).toBe(QUICK_LOOK_EVEN_POSITION);
    expect(sharePosition(200, 100, "4x")).toBeCloseTo(QUICK_LOOK_EVEN_POSITION + (1 - QUICK_LOOK_EVEN_POSITION) / 2, 10);
    expect(sharePosition(400, 100, "4x")).toBe(1);
    // Beyond the span is still the end of the ramp, never past it.
    expect(sharePosition(4_000, 100, "4x")).toBe(1);
    expect(sharePosition(1, 100, "4x")).toBe(0);
    // A wider span spends the same ramp on more doublings.
    expect(sharePosition(400, 100, "8x")).toBeCloseTo(QUICK_LOOK_EVEN_POSITION + (1 - QUICK_LOOK_EVEN_POSITION) * (2 / 3), 10);
    expect(sharePosition(200, 100, "2x")).toBe(1);
    expect(spanFactor("2x")).toBe(2);
    expect(spanFactor("8x")).toBe(8);
  });

  test("takes the even share over the cells that declare the metric", () => {
    const mixed = account({
      cells: [
        cell(0, 0, load(300, null, 3)),
        cell(0, 1, load(100, 40, 1)),
        cell(1, 0, load(200, 20, 2)),
      ],
    });
    // Bytes: every cell declares them.
    expect(evenShare(mixed, "bytes")).toBe(200);
    // Records: the cell that declared none is not a zero, so it is not counted.
    expect(evenShare(mixed, "records")).toBe(30);
    // No declared load at all is no share, which draws every cell empty.
    expect(evenShare(account({ cells: [cell(0, 0, load(0, 0, 0))] }), "bytes")).toBeNull();
    expect(evenShare(account({ cells: [cell(0, 0, load(10, null, 1))] }), "records")).toBeNull();
  });

  test("counts what a drawn head and a drawn cell stand for, not how many are drawn", () => {
    const plain = head("row:0", "#0", load(100, 10, 1));
    const range = head("rows:0-13", "#0–#13", load(1_400, 140, 14), 14);

    expect(headMembers(plain)).toBe(1);
    expect(headMembers(range)).toBe(14);
    expect(axisMembers([range, head("rows:14-26", "#14–#26", load(1_300, 130, 13), 13)])).toBe(27);
    expect(cellCrossings(range, plain)).toBe(14);
    expect(cellCrossings(range, range)).toBe(196);
    // A head stands for its own members across every member of the other axis,
    // which is what puts it on the same scale as the cells beneath it.
    expect(headCrossings(range, 12)).toBe(168);
    expect(headCrossings(plain, 12)).toBe(12);
  });

  test("spreads the share over member crossings, so an uneven fold still reads even", () => {
    // 27 Row Groups, each carrying the same 100 bytes in each of two Columns.
    // A perfectly even file: nothing in it is skewed, in either state.
    const members = 27;
    const columns = 2;
    const perCrossing = 100;

    const all = account({
      rows: Array.from({ length: members }, (_unused, index) =>
        head(`row:${index}`, `#${index}`, load(perCrossing * columns, 2, 2))),
      columns: Array.from({ length: columns }, (_unused, index) =>
        head(`column:${index}`, `c${index}`, load(perCrossing * members, members, members))),
      cells: Array.from({ length: members }, (_unused, row) =>
        Array.from({ length: columns }, (_unused2, column) =>
          cell(row, column, load(perCrossing, 1, 1)))).flat(),
    });

    expect(evenShare(all, "bytes")).toBe(perCrossing);
    for (const one of all.cells) {
      const crossings = cellCrossings(all.rows[one.row], all.columns[one.column]);
      expect(sharePosition(
        loadValue(one.load, "bytes"),
        expectedLoad(perCrossing, crossings),
        "4x",
      )).toBe(QUICK_LOOK_EVEN_POSITION);
    }

    // The same file folded, which is where the ranges are uneven: 13 members in
    // one and 14 in the other, because 27 does not divide by 2.
    const folded = account({
      rows: [
        head("rows:0-12", "#0–#12", load(13 * columns * perCrossing, 26, 26), 13),
        head("rows:13-26", "#13–#26", load(14 * columns * perCrossing, 28, 28), 14),
      ],
      columns: all.columns,
      cells: [
        cell(0, 0, load(1_300, 13, 13)),
        cell(0, 1, load(1_300, 13, 13)),
        cell(1, 0, load(1_400, 14, 14)),
        cell(1, 1, load(1_400, 14, 14)),
      ],
    });

    // Per crossing, not per cell: 5,400 bytes over 54 crossings is the same
    // 100 the un-elided picture read.
    expect(evenShare(folded, "bytes")).toBe(perCrossing);
    for (const one of folded.cells) {
      const crossings = cellCrossings(folded.rows[one.row], folded.columns[one.column]);
      expect(sharePosition(
        loadValue(one.load, "bytes"),
        expectedLoad(perCrossing, crossings),
        "4x",
      )).toBe(QUICK_LOOK_EVEN_POSITION);
    }

    // The skew the fold would have invented: a share taken per DRAWN cell is
    // 1,350, which draws the 14-member range warm and the 13-member one cool
    // on a file where every member weighs exactly the same.
    expect(sharePosition(1_400, 1_350, "4x")).toBeGreaterThan(QUICK_LOOK_EVEN_POSITION);
    expect(sharePosition(1_300, 1_350, "4x")).toBeLessThan(QUICK_LOOK_EVEN_POSITION);
  });

  test("reads a folded cell at twice what it was expected to carry one doubling above even", () => {
    // Three ranges over 40 Row Groups: 13, 14, 13. The first carries twice the
    // load of its members' share and the last carries nothing at all.
    const folded = account({
      rows: [
        head("rows:0-12", "#0–#12", load(2_600, 26, 26), 13),
        head("rows:13-26", "#13–#26", load(1_400, 14, 14), 14),
        head("rows:27-39", "#27–#39", load(0, 0, 0), 13),
      ],
      columns: [head("column:0", "vendor_id", load(4_000, 40, 40))],
      cells: [
        cell(0, 0, load(2_600, 26, 26)),
        cell(1, 0, load(1_400, 14, 14)),
        cell(2, 0, load(0, 0, 0)),
      ],
    });

    const even = evenShare(folded, "bytes");
    // 4,000 bytes over 40 member crossings. The empty range still stands for
    // its members: an even share that skipped them would flatter the file.
    expect(even).toBe(100);
    expect(expectedLoad(even, cellCrossings(folded.rows[0], folded.columns[0]))).toBe(1_300);

    expect(sharePosition(2_600, expectedLoad(even, 13), "4x"))
      .toBeCloseTo(QUICK_LOOK_EVEN_POSITION + (1 - QUICK_LOOK_EVEN_POSITION) / 2, 10);
    // The range that carries exactly its members' share is still even, and the
    // one that carries nothing is nowhere on the ramp rather than at its foot.
    expect(sharePosition(1_400, expectedLoad(even, 14), "4x")).toBe(QUICK_LOOK_EVEN_POSITION);
    expect(sharePosition(0, expectedLoad(even, 13), "4x")).toBeNull();
  });

  test("puts a head and the cells beneath it on one scale", () => {
    // Every crossing carries 100 bytes, so nothing here is skewed: not a cell,
    // not a row that sums four of them, not a column that sums three.
    const flat = account({
      rows: Array.from({ length: 3 }, (_unused, index) =>
        head(`row:${index}`, `#${index}`, load(400, 4, 4))),
      columns: Array.from({ length: 4 }, (_unused, index) =>
        head(`column:${index}`, `c${index}`, load(300, 3, 3))),
      cells: Array.from({ length: 3 }, (_unused, row) =>
        Array.from({ length: 4 }, (_unused2, column) =>
          cell(row, column, load(100, 1, 1)))).flat(),
    });
    const even = evenShare(flat, "bytes");
    const rows = axisMembers(flat.rows);
    const columns = axisMembers(flat.columns);

    expect(even).toBe(100);
    expect(sharePosition(400, expectedLoad(even, headCrossings(flat.rows[0], columns)), "4x"))
      .toBe(QUICK_LOOK_EVEN_POSITION);
    expect(sharePosition(300, expectedLoad(even, headCrossings(flat.columns[0], rows)), "4x"))
      .toBe(QUICK_LOOK_EVEN_POSITION);

    // And a folded head over the same even members: the range stands for 13 of
    // them across all four columns, so it is expected to carry 5,200 bytes.
    const range = head("rows:0-12", "#0–#12", load(5_200, 52, 52), 13);
    expect(headCrossings(range, columns)).toBe(52);
    expect(sharePosition(5_200, expectedLoad(even, headCrossings(range, columns)), "4x"))
      .toBe(QUICK_LOOK_EVEN_POSITION);
  });

  test("leaves a cell that declares no records out of the share, crossings and all", () => {
    const folded = account({
      rows: [
        head("rows:0-9", "#0–#9", load(1_000, null, 10), 10),
        head("row:10", "#10", load(100, 10, 1)),
      ],
      columns: [head("column:0", "vendor_id", load(1_100, null, 11))],
      cells: [
        cell(0, 0, load(1_000, null, 10)),
        cell(1, 0, load(100, 10, 1)),
      ],
    });

    // Bytes: 1,100 over eleven crossings, the folded range counted as ten.
    expect(evenShare(folded, "bytes")).toBe(100);
    // Records: the range declares none, so neither its load nor its ten
    // crossings are in the share — ten crossings of nothing would halve it.
    expect(evenShare(folded, "records")).toBe(10);
    expect(declaredValue(folded.cells[0].load, "records")).toBeNull();
    expect(declaredValue(folded.cells[0].load, "bytes")).toBe(1_000);
    expect(loadValue(folded.cells[0].load, "records")).toBe(0);
  });

  test("clamps a cell at three times its share to the high end only at Range 2×", () => {
    // The Range control is what a heavily skewed picture is read with: at 2×
    // everything past a doubling is the same red, at 4× the same cell still has
    // ramp above it.
    expect(sharePosition(300, 100, "2x")).toBe(1);
    const wider = sharePosition(300, 100, "4x");
    expect(wider).toBeGreaterThan(QUICK_LOOK_EVEN_POSITION);
    expect(wider).toBeLessThan(1);
    expect(wider).toBeCloseTo(
      QUICK_LOOK_EVEN_POSITION + (1 - QUICK_LOOK_EVEN_POSITION) * (Math.log2(3) / 2),
      10,
    );
  });

  test("states a node's ratio against its even share, or that it declares none", () => {
    // The one line the tip and the pinned strip add to a node's readings. A
    // fill can only say "heavier than even"; the reader's next question is
    // always "by how much".
    expect(shareRatio(1_400, expectedLoad(100, 10))).toBeCloseTo(1.4, 10);
    expect(shareRatio(1_400, expectedLoad(null, 10))).toBeNull();
    expect(shareRatio(1_400, expectedLoad(100, 0))).toBeNull();

    expect(shareLine(load(1_400, 140, 14), 10, 100, "bytes", t, formats))
      .toEqual({ term: "Against the even share", value: "1.4×" });
    // A declared zero is a reading, and the strongest one on the page.
    expect(shareLine(load(0, 0, 0), 10, 100, "bytes", t, formats).value).toBe("0.0×");
    // A node that declares no records has no ratio on records, and a layer
    // with no even share has none for anybody.
    expect(shareLine(load(1_400, null, 14), 10, 100, "records", t, formats).value)
      .toBe("not declared");
    expect(shareLine(load(1_400, 140, 14), 10, null, "bytes", t, formats).value)
      .toBe("not declared");
  });

  test("gives a zero whole no shares rather than equal ones", () => {
    expect(share(50, 200)).toBe(0.25);
    expect(share(300, 200)).toBe(1);
    expect(share(50, 0)).toBe(0);
  });
});

describe("the Quick Look ramp", () => {
  test("falls back to the tokens' own stops when there is no document to ask", () => {
    // Under `bun test` there is no style engine, and a picture that silently
    // lost its colours there would be a picture the presentation tests cannot
    // read at all.
    expect(readQuickLookRamp()).toEqual(QUICK_LOOK_FALLBACK_RAMP);
  });

  test("keeps the ramp's two ends exactly where the tokens put them", () => {
    const lut = buildQuickLookLut(QUICK_LOOK_FALLBACK_RAMP);

    expect(lut).toHaveLength(QUICK_LOOK_LUT_STEPS);
    // The legend's gradient and a cell's fill come from this table, so an end
    // that drifted from its token would be a legend that lies about the cells.
    expect(lut[0].background).toBe(QUICK_LOOK_FALLBACK_RAMP.stops[0]);
    expect(lut[lut.length - 1].background)
      .toBe(QUICK_LOOK_FALLBACK_RAMP.stops[QUICK_LOOK_FALLBACK_RAMP.stops.length - 1]);
    expect(fillAt(lut, 0)?.background).toBe(QUICK_LOOK_FALLBACK_RAMP.stops[0]);
    expect(fillAt(lut, 1)?.background).toBe(QUICK_LOOK_FALLBACK_RAMP.stops[4]);
    // Interpolated in OKLab rather than sRGB, so the middle is the ramp's own
    // amber rather than the muddy band a straight sRGB mix passes through.
    expect(lut[24].background).not.toBe(lut[0].background);
    expect(lutGradient(lut)?.startsWith("linear-gradient(to right, #2e9848 0.0%")).toBe(true);
  });

  test("takes a cell's ink from the fill it sits on, by luminance", () => {
    const lut = buildQuickLookLut(QUICK_LOOK_FALLBACK_RAMP);

    // The one exception the colour rules make: the fill IS the background, and
    // no token knows which one a cell drew.
    expect(lut[0].ink).toBe(QUICK_LOOK_FALLBACK_RAMP.inkOnDark);
    expect(lut[24].ink).toBe(QUICK_LOOK_FALLBACK_RAMP.inkOnLight);
    expect(lut[24].luminance).toBeGreaterThan(lut[0].luminance);
  });

  test("draws no fills at all rather than inventing them from an unreadable stop", () => {
    expect(buildQuickLookLut({
      stops: ["#2e9848", "var(--missing)", "#f88b00", "#f53e36", "#d0183a"],
      inkOnLight: "#1f1f1f",
      inkOnDark: "#ffffff",
    })).toEqual([]);
    expect(fillAt([], 0.5)).toBeNull();
    expect(lutGradient([])).toBeUndefined();
  });
});

describe("the Quick Look fold and twin", () => {
  test("reads the strip's counts off the heads, not off a note", () => {
    // The strip's offer is the one sentence a reader decides with, so it has to
    // say what "all" would draw. A range counts what it folded; a head that
    // stands only for itself counts one.
    const folded = quickLookFold(account({
      rows: [
        head("rows:0-13", "#0–#13", load(300, 30, 3), 14),
        head("rows:14-27", "#14–#27", load(100, 10, 1), 14),
      ],
      columns: [
        head("column:0", "vendor_id", load(250, 25, 2)),
        head("column:1", "fare", load(150, 15, 2)),
      ],
    }));

    expect(folded.rows).toEqual({ drawn: 2, members: 28, folded: true });
    expect(folded.columns).toEqual({ drawn: 2, members: 2, folded: false });
    expect(folded.folded).toBe(true);

    // A short layer elides nothing, so there is no strip at all.
    const whole = quickLookFold(account());
    expect(whole.rows).toEqual({ drawn: 2, members: 2, folded: false });
    expect(whole.folded).toBe(false);
  });

  test("keeps the margins a reading of every member in both states", () => {
    // A folded head's load is the sum of the heads it stands for, so the grand
    // total is the same number whichever picture is drawn. A fold that also
    // reduced the totals would be a coverage rule wearing a height rule's face.
    const members = Array.from(
      { length: 28 },
      (_unused, index) => head(`row:${index}`, `#${index}`, load(index, index, 1)),
    );
    const bytes = members.reduce((total, item) => total + item.load.bytes, 0);

    const all = quickLookTotals(account({ rows: members }));
    const folded = quickLookTotals(account({
      rows: [
        head("rows:0-13", "#0–#13", load(
          members.slice(0, 14).reduce((total, item) => total + item.load.bytes, 0),
          null,
          14,
        ), 14),
        head("rows:14-27", "#14–#27", load(
          members.slice(14).reduce((total, item) => total + item.load.bytes, 0),
          null,
          14,
        ), 14),
      ],
    }));

    expect(all.rows).toHaveLength(28);
    expect(all.all.bytes).toBe(bytes);
    expect(folded.rows).toHaveLength(2);
    expect(folded.all.bytes).toBe(bytes);
  });

  test("carries every row of the account it was handed into the twin", () => {
    const drawn = account({
      rows: [
        ...account().rows,
        head("row:2", "#2", load(7, 7, 1)),
      ],
      // Row 2 crosses nothing, so its cells are absences rather than zeros.
      cells: account().cells,
    });

    const twin = twinRows(drawn, "bytes");
    expect(twin).toHaveLength(3);
    expect(twin[0].values).toEqual([200, 100]);
    expect(twin[0].total).toBe(300);
    // A crossing the account never made is not a zero, and the twin prints the
    // difference rather than filling it in.
    expect(twin[2].values).toEqual([null, null]);
    expect(twin[2].total).toBe(7);

    expect(twinRows(drawn, "leaves")[0].values).toEqual([2, 1]);
    expect(twinRows(drawn, "records")[1].values).toEqual([5, 5]);
  });
});

describe("Quick Look column tracks", () => {
  const columns = [
    head("0", "vendor_id", load(10, 1, 1)),
    head("1", "payment.tip_amount", load(10, 1, 1)),
    head("2", "trip_id", load(10, 1, 1)),
  ];

  test("draws every column compact while nothing is expanded", () => {
    // One repeat for the whole axis: the 32px cell floor, and `1fr` spreading
    // whatever the card has across columns that are all the same width.
    expect(quickLookColumnTracks(columns, new Set())).toBe(
      `minmax(96px, 168px) repeat(3, minmax(${QUICK_LOOK_COLUMN_FLOOR}px, 1fr)) minmax(80px, 150px)`,
    );
    expect(quickLookColumnTracks([], new Set())).toBe(
      "minmax(96px, 168px) repeat(0, minmax(32px, 1fr)) minmax(80px, 150px)",
    );
  });

  test("widens the expanded column's track and no other", () => {
    // The tracks are listed one by one so the expanded one can read its head's
    // own `max-content` minimum; the other two stay on the floor, which is what
    // makes this one column widening rather than the picture re-laying out.
    expect(quickLookColumnTracks(columns, new Set([columnNodeKey(columns[1])]))).toBe(
      "minmax(96px, 168px)"
        + " minmax(32px, 1fr) minmax(auto, 1fr) minmax(32px, 1fr)"
        + " minmax(80px, 150px)",
    );
  });

  test("reads column node keys, and ignores a key no column carries", () => {
    // The set holds what the card's click delegation resolves — a node key —
    // and an account whose columns changed under a stale key is compact again
    // rather than listing three tracks that all say the same thing.
    expect(quickLookColumnTracks(columns, new Set(["1"]))).toBe(
      quickLookColumnTracks(columns, new Set()),
    );
    expect(quickLookColumnTracks(columns, new Set(["column:2"]))).toContain(
      "minmax(32px, 1fr) minmax(32px, 1fr) minmax(auto, 1fr)",
    );
  });

  test("names the cap an expanded head prints inside", () => {
    // The sheet applies it (`.quick-look-head.is-expanded`); the number lives
    // beside the floor so the two bounds of a column have one home.
    expect(QUICK_LOOK_COLUMN_EXPANDED_CAP).toBe(320);
    expect(QUICK_LOOK_COLUMN_EXPANDED_CAP).toBeGreaterThan(QUICK_LOOK_COLUMN_FLOOR);
  });
});

describe("Quick Look nested segments", () => {
  test("splits a nested name on its dots and keeps every segment", () => {
    expect(nestedSegments("a.b.c")).toEqual(["a", "b", "c"]);
    expect(nestedSegments("route_segments.list.element"))
      .toEqual(["route_segments", "list", "element"]);
  });

  test("makes one segment of a name with no dot", () => {
    expect(nestedSegments("vendor_id")).toEqual(["vendor_id"]);
  });

  test("prints no empty segment, and never nothing at all", () => {
    expect(nestedSegments("payment..type")).toEqual(["payment", "type"]);
    expect(nestedSegments(".leading")).toEqual(["leading"]);
    // A label that is nothing but dots keeps its verbatim self: evidence the
    // account carried is printed as it stands rather than swallowed.
    expect(nestedSegments(".")).toEqual(["."]);
  });
});

/**
 * The guide behind the card's ⓘ (ADR-0087, Phase 11).
 *
 * The five sentences used to be five elements around the picture, where the
 * owner measured them at 180px of preamble above a 480px card. They are pure
 * now for the reason the margins are: they are the same words on every picture,
 * and a host that had to reassemble them out of six catalog keys would print a
 * different guide than the one on screen. Radix does not render a closed
 * popover, so this is also the only place they can be read at all.
 */
describe("Quick Look info paragraphs", () => {
  test("reads the picture in order: the axes, the scale, the palette, the pin", () => {
    const paragraphs = quickLookInfoParagraphs(account(), "bytes", "4x", t, formats);

    expect(paragraphs).toHaveLength(4);
    // The axes say where a cell is and the colour sentence says what its fill
    // means; one paragraph, because a reader who has to look elsewhere for the
    // second one reads the picture wrong.
    expect(paragraphs[0]).toBe(
      "Row Groups down · Columns across · each cell sums its pages"
        + " · Colour reads each cell against its even share:"
        + " yellow is even, green is lighter, red is heavier.",
    );
    // 1× is a load per ONE crossing of the two axes, in their singular words,
    // and both ends of the ramp are the range the reader picked.
    expect(paragraphs[1]).toBe(
      `1× is ${formats.bytes(100)} per Row Group × Column`
        + " · green at 1/4 of it or less · red at 4× or more",
    );
    expect(paragraphs[2]).toStartWith("Not colour-blind safe");
    expect(paragraphs[3]).toStartWith("Click a cell or a head to pin its reading here");
  });

  test("moves both ends of the ramp with the chosen range", () => {
    expect(quickLookInfoParagraphs(account(), "bytes", "2x", t, formats)[1])
      .toBe(`1× is ${formats.bytes(100)} per Row Group × Column`
        + " · green at 1/2 of it or less · red at 2× or more");
    expect(quickLookInfoParagraphs(account(), "bytes", "8x", t, formats)[1])
      .toBe(`1× is ${formats.bytes(100)} per Row Group × Column`
        + " · green at 1/8 of it or less · red at 8× or more");
  });

  test("says whose reading is missing when the layer declares no even share", () => {
    // A layer that declares no record count has no denominator to be a share
    // of, so the guide names the metric rather than printing a ratio against
    // a number nobody has.
    const bytesOnly = account({
      cells: [
        cell(0, 0, load(200, null, 2)),
        cell(0, 1, load(100, null, 1)),
        cell(1, 0, load(50, null, 0)),
        cell(1, 1, load(50, null, 1)),
      ],
    });
    expect(evenShare(bytesOnly, "records")).toBeNull();
    expect(quickLookInfoParagraphs(bytesOnly, "records", "4x", t, formats)[1])
      .toBe("Nothing at this layer declares values, so no cell is coloured.");
  });

  test("names a classified axis only on an account that has one", () => {
    // A native axis claims nothing, so the guide is four paragraphs; a
    // classified one gains its own, before the pin hint and after the palette.
    const classified = quickLookInfoParagraphs(
      account({ columnsNative: false }),
      "bytes",
      "4x",
      t,
      formats,
    );
    expect(classified).toHaveLength(5);
    expect(classified[3]).toBe(
      "Columns is a reading of the pages in this account, not a layer the source wrote.",
    );
    expect(classified[4]).toStartWith("Click a cell or a head to pin its reading here");
    expect(quickLookInfoParagraphs(account(), "bytes", "4x", t, formats).join(" "))
      .not.toContain("not a layer the source wrote");
  });

  test("names one leaf when a cell IS one, and a sum when it is many", () => {
    // The same distinction the caption used to draw beside the picture: a Page
    // on a Column Chunk's picture is a leaf; a Column Chunk on the file's
    // picture is a sum of its Pages.
    const leaves = account({
      cells: [
        cell(0, 0, load(200, 20, 1)),
        cell(0, 1, load(100, 10, 1)),
        cell(1, 0, load(50, 5, 1)),
        cell(1, 1, load(50, 5, 1)),
      ],
    });
    expect(quickLookInfoParagraphs(leaves, "bytes", "4x", t, formats)[0])
      .toStartWith("Row Groups down · Columns across · one cell is one page");
  });
});

/**
 * A narrowed subject, as the model reads it (ADR-0087, Phase 13).
 *
 * The owner's decision of 2026-09-12: the filter earns wire status as part of
 * the subject, and a narrowed picture is coloured on the WHOLE target's even
 * share. Every colour, the legend's 1× and every column line's ratio come from
 * one function, so the decision holds or fails in one place.
 */
describe("a narrowed Quick Look subject", () => {
  /** The two rows of the account above whose label holds `#0`, and the whole. */
  const narrowed = (overrides: Partial<QuickLookAccount> = {}): QuickLookAccount => account({
    subject: { kind: "target", rowFilter: "#0" },
    rows: [head("row:0", "#0", load(300, 30, 3))],
    cells: [cell(0, 0, load(200, 20, 2)), cell(0, 1, load(100, 10, 1))],
    columns: [
      head("column:0", "vendor_id", load(200, 20, 2)),
      head("column:1", "fare", load(100, 10, 1)),
    ],
    rowFilter: { text: "#0", matched: 1, of: 2 },
    scale: { load: load(400, 40, 4), crossings: 4 },
    coverage: { kind: "complete", leaves: 3 },
    ...overrides,
  });

  test("is coloured on the whole target's even share, not on its own subset", () => {
    // The whole account: 400 bytes over four crossings.
    expect(evenShare(account(), "bytes")).toBe(100);
    // The narrowed one draws 300 bytes over two crossings — 150 on its own
    // terms — and is read against the table's 100 all the same, so a cell keeps
    // its colour as the list beside it shortens.
    expect(evenShare(narrowed(), "bytes")).toBe(100);
    expect(evenShare(narrowed(), "records")).toBe(10);
    // The bar lengths are the drawn account's, because a bar is a share of the
    // heaviest thing on screen and not of a table the reader cannot see.
    const totals = quickLookTotals(narrowed());
    expect(quickLookMaxima(narrowed(), totals, "bytes").cell).toBe(200);
    // A scale nothing declared on this metric has no share to be against.
    expect(evenShare(narrowed({ scale: { load: load(400, null, 4), crossings: 4 } }), "records"))
      .toBeNull();
    expect(evenShare(narrowed({ scale: { load: load(0, 0, 0), crossings: 0 } }), "bytes"))
      .toBeNull();
  });

  test("names itself by what it kept, of how many, and of what", () => {
    expect(subjectLabel(account().subject, t, formats, account()))
      .toBe("This target");
    expect(subjectLabel(narrowed().subject, t, formats, narrowed()))
      .toBe("1 of 2 row groups matching “#0”");
    // The subject alone carries the text and not the counts, so a caller with
    // no account still gets the target's own word rather than a broken sentence.
    expect(subjectLabel(narrowed().subject, t, formats)).toBe("This target");
  });

  test("states in the ⓘ that its colours are the whole target's", () => {
    const paragraphs = quickLookInfoParagraphs(narrowed(), "bytes", "4x", t, formats);
    expect(paragraphs).toHaveLength(5);
    // Right after what 1× is, because it is what 1× is a share OF.
    expect(paragraphs[2]).toStartWith("Colour is read against the whole target");
    expect(paragraphs[2]).toContain("row groups");
    // And never on an unfiltered picture, where it would be a caveat about
    // nothing.
    expect(quickLookInfoParagraphs(account(), "bytes", "4x", t, formats).join(" "))
      .not.toContain("Colour is read against the whole target");
  });

  test("is its own subject, named by the text the reader typed", () => {
    const target: QuickLookAccount["subject"] = { kind: "target" };
    expect(quickLookFilteredSubject(target, "east"))
      .toEqual({ kind: "target", rowFilter: "east" });
    // The trim decides identity, and an empty filter is the whole target again
    // rather than a subject that narrows nothing.
    expect(quickLookFilteredSubject(target, "  east  "))
      .toEqual({ kind: "target", rowFilter: "east" });
    expect(quickLookFilteredSubject(target, "   ")).toEqual({ kind: "target" });
    expect(quickLookFilteredSubject(target, undefined)).toEqual({ kind: "target" });
    // Nothing beneath the target has rows of its own to narrow.
    const partition: QuickLookAccount["subject"] = {
      kind: "paimonPartition",
      partitionReference: "p-0" as never,
    };
    expect(quickLookFilteredSubject(partition, "east")).toBe(partition);
  });

  test("keeps the last drawn picture while the next one is in flight", () => {
    const state = (subject: QuickLookAccount["subject"], data: QuickLookAccount | null) => ({
      requestId: "r",
      request: { subject, detail: "folded" as const },
      data,
      loading: data === null,
      error: null,
    });
    const route: QuickLookAccount["subject"] = { kind: "target" };
    const east: QuickLookAccount["subject"] = { kind: "target", rowFilter: "east" };
    const eastern: QuickLookAccount["subject"] = { kind: "target", rowFilter: "eastern" };
    const held = {
      [quickLookKey({ subject: route, detail: "folded" })]: state(route, account()),
      [quickLookKey({ subject: east, detail: "folded" })]: state(east, narrowed()),
      [quickLookKey({ subject: eastern, detail: "folded" })]: state(eastern, null),
    };

    // The subject the reader is looking for, once it has landed.
    const landed = drawnQuickLookSubject({ route, filter: "east", accounts: held });
    expect(landed.subject).toEqual(east);
    expect(landed.foldedKey).toBe(quickLookKey({ subject: east, detail: "folded" }));
    expect(landed.allKey).toBe(quickLookKey({ subject: east, detail: "all" }));
    expect(landed.stale).toBe(false);

    // While the next keystroke's projection is in flight, the last drawn
    // picture stands: a reader cannot aim at a picture that blanks as they type.
    const typing = drawnQuickLookSubject({
      route,
      filter: "eastern",
      accounts: held,
      previous: east,
    });
    expect(typing.subject).toEqual(east);
    expect(typing.stale).toBe(true);

    // With nothing drawn before, the Route's own account stands in — it is the
    // one account a page is never without.
    expect(drawnQuickLookSubject({ route, filter: "eastern", accounts: held }).subject)
      .toEqual(route);

    // A cleared filter is the Route's subject at once, however it landed: the
    // whole target is what the Route asked for and what every page draws.
    expect(drawnQuickLookSubject({ route, filter: "", accounts: {} }).subject).toEqual(route);
    expect(drawnQuickLookSubject({ route, filter: "", accounts: {} }).stale).toBe(false);

    // A narrowed subject whose projection FAILED is drawn, not skipped: the
    // error is the reading, and the card states it.
    const failed = {
      [quickLookKey({ subject: eastern, detail: "folded" })]: {
        ...state(eastern, null),
        loading: false,
        error: "the projection refused it",
      },
    };
    expect(drawnQuickLookSubject({ route, filter: "eastern", accounts: failed }).subject)
      .toEqual(eastern);
  });
});
