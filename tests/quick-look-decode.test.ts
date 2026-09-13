import { describe, expect, test } from "bun:test";
import { inspectorApi } from "../src/api";
import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { mockOverview } from "../src/mockData";
import type { QuickLookRequest } from "../src/types";

/**
 * The Quick Look contract (ADR-0087), at its two seams.
 *
 * A picture is drawn from a projection the reader cannot check, so the decoder
 * is where the account's honesty is enforced: an axis word nobody defined, a
 * load that is not a count, a cell addressing a row the account never carried,
 * or an axis longer than one projection may publish all mean the payload and
 * this contract have drifted, and a half-decoded picture would look complete.
 */

function head(key: string, label: string, extra: Record<string, unknown> = {}) {
  return {
    key,
    label,
    short: label,
    load: { bytes: 16, records: 4, deleteRecords: null, leaves: 1 },
    identity: null,
    folded: null,
    ...extra,
  };
}

function account(overrides: Record<string, unknown> = {}) {
  return {
    subject: { kind: "target" },
    detail: "folded",
    rowKind: "rowGroup",
    columnKind: "column",
    rowsNative: true,
    columnsNative: true,
    leafKind: "page",
    recordWord: "values",
    rows: [head("row:0", "#0")],
    columns: [head("column:0", "vendor_id")],
    cells: [{
      row: 0,
      column: 0,
      load: { bytes: 16, records: 4, deleteRecords: null, leaves: 1 },
      identity: { kind: "parquetColumnChunk", rowGroup: 0, column: 0 },
      flags: ["dictionary"],
    }],
    ribbon: null,
    coverage: { kind: "complete", leaves: 1 },
    provenance: "accountDerived",
    notes: [],
    ...overrides,
  };
}

describe("the Quick Look account decoder", () => {
  test("accepts a complete account and keeps its evidence verbatim", () => {
    const decoded = normalizeQuickLookAccount(account());

    expect(decoded.subject).toEqual({ kind: "target" });
    expect(decoded.rowKind).toBe("rowGroup");
    expect(decoded.columns[0]?.label).toBe("vendor_id");
    expect(decoded.cells[0]?.flags).toEqual(["dictionary"]);
    expect(decoded.cells[0]?.identity)
      .toEqual({ kind: "parquetColumnChunk", rowGroup: 0, column: 0 });
    expect(decoded.coverage).toEqual({ kind: "complete", leaves: 1 });
    expect(decoded.provenance).toBe("accountDerived");
  });

  test("rejects a word no format defined", () => {
    // The card prints axis, leaf and record words from a catalog keyed by these
    // unions. An unknown one has no key, so it would print nothing at all.
    expect(() => normalizeQuickLookAccount(account({ rowKind: "shard" }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({ leafKind: "segment" }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({ recordWord: "tuples" }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      subject: { kind: "deltaFile", file: 0 },
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      cells: [{ ...account().cells[0], flags: ["compacted"] }],
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      ribbon: [{
        key: "r",
        kind: "changelog",
        label: "Changelog",
        lead: null,
        bytes: 0,
        members: [],
        chain: true,
      }],
    }))).toThrow();
  });

  test("rejects a load or an index that is not a count", () => {
    expect(() => normalizeQuickLookAccount(account({
      rows: [head("row:0", "#0", { load: { bytes: -1, records: 4, deleteRecords: null, leaves: 1 } })],
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      rows: [head("row:0", "#0", { load: { bytes: "16", records: 4, deleteRecords: null, leaves: 1 } })],
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      cells: [{ ...account().cells[0], row: -1 }],
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      subject: { kind: "parquetRowGroup", rowGroup: -3 },
    }))).toThrow();
  });

  test("rejects a cell that addresses an axis position the account never carried", () => {
    // The whole picture is drawn by indexing the two axes, so an out-of-range
    // cell is a hole in the matrix that renders as a missing reading rather
    // than as the mismatch it is.
    expect(() => normalizeQuickLookAccount(account({
      cells: [{ ...account().cells[0], column: 1 }],
    }))).toThrow();
  });

  test("holds each state of detail to its own bounds", () => {
    const axis = (prefix: string, length: number) => Array.from(
      { length },
      (_, index) => head(`${prefix}:${index}`, `#${index}`),
    );

    // The folded form is 24 × 48 by construction, so one more of either is an
    // elided picture nobody can draw.
    const foldedRows = axis("row", QUICK_LOOK_LIMITS.foldedRows + 1);
    expect(() => normalizeQuickLookAccount(account({ rows: foldedRows, cells: [] })))
      .toThrow();
    expect(() => normalizeQuickLookAccount(account({
      columns: axis("column", QUICK_LOOK_LIMITS.foldedColumns + 1),
      cells: [],
    }))).toThrow();

    // The same axis on an `all` account is exactly what the reader asked for.
    expect(normalizeQuickLookAccount(account({
      detail: "all",
      rows: foldedRows,
      cells: [],
    })).rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows + 1);

    // And the un-elided bounds hold it in turn.
    expect(() => normalizeQuickLookAccount(account({
      detail: "all",
      rows: axis("row", QUICK_LOOK_LIMITS.allRows + 1),
      cells: [],
    }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({
      detail: "all",
      columns: axis("column", QUICK_LOOK_LIMITS.allColumns + 1),
      cells: [],
    }))).toThrow();
  });

  test("rejects a detail no state of the contract names", () => {
    expect(() => normalizeQuickLookAccount(account({ detail: "ranged" }))).toThrow();
    expect(() => normalizeQuickLookAccount(account({ detail: undefined }))).toThrow();
  });

  test("rejects a folded head on an account that elides nothing", () => {
    // The owner's rule: once the reader has asked for all, nothing may be
    // elided any more. A fold here would draw as a head with no way past it.
    expect(() => normalizeQuickLookAccount(account({
      detail: "all",
      rows: [head("rows:0-3", "#0–#3", { folded: 4 })],
      cells: [],
    }))).toThrow();
    // The same head on the folded account is the ordinary case.
    expect(normalizeQuickLookAccount(account({
      rows: [head("rows:0-3", "#0–#3", { folded: 4 })],
      cells: [],
    })).rows[0]?.folded).toBe(4);
  });

  test("rejects verbatim evidence longer than its declared bound", () => {
    expect(() => normalizeQuickLookAccount(account({
      rows: [head("row:0", "x".repeat(QUICK_LOOK_LIMITS.labelBytes + 1))],
      cells: [],
    }))).toThrow();
  });

  test("accepts a leaf column's Schema field as a head's identity", () => {
    // A Parquet column head opens the column's own page (ADR-0087, Phase 10),
    // and the address is the field id — verbatim evidence, not a number — so
    // the decoder holds it to a label's bound and to nothing else.
    const decoded = normalizeQuickLookAccount(account({
      columns: [head("column:6", "payment.type", {
        identity: { kind: "parquetColumn", column: 6, fieldId: "payment.type" },
      })],
      cells: [],
    }));

    expect(decoded.columns[0]?.identity)
      .toEqual({ kind: "parquetColumn", column: 6, fieldId: "payment.type" });
  });

  test("rejects a column identity with no ordinal or no field to open", () => {
    const column = (identity: Record<string, unknown>) => () =>
      normalizeQuickLookAccount(account({
        columns: [head("column:6", "payment.type", { identity })],
        cells: [],
      }));

    // An ordinal is an axis position, so it is a non-negative safe integer.
    expect(column({ kind: "parquetColumn", column: -1, fieldId: "a" })).toThrow();
    expect(column({ kind: "parquetColumn", column: 1.5, fieldId: "a" })).toThrow();
    expect(column({ kind: "parquetColumn", column: 2 ** 60, fieldId: "a" })).toThrow();
    // And an empty or absent field id addresses no page at all: a head that
    // carried one would draw as a way down and open nothing.
    expect(column({ kind: "parquetColumn", column: 6, fieldId: "" })).toThrow();
    expect(column({ kind: "parquetColumn", column: 6 })).toThrow();
    // The path is bounded exactly as a label is: a deeply nested schema writes
    // paths at any length, and the same account must decode on every file.
    expect(column({
      kind: "parquetColumn",
      column: 6,
      fieldId: "x".repeat(QUICK_LOOK_LIMITS.labelBytes + 1),
    })).toThrow();
  });

  test("rejects a fold that claims one head's identity", () => {
    // A range stands for several heads. Publishing the first member's identity
    // would make the fold openable as if it were the thing it summarises.
    expect(() => normalizeQuickLookAccount(account({
      rows: [head("rows:0-3", "#0-#3", {
        folded: 4,
        identity: { kind: "parquetRowGroup", rowGroup: 0 },
      })],
      cells: [],
    }))).toThrow();
  });

  test("accepts a nested population in any axis word the account could name", () => {
    // The decoder validates the shape, not one format's reading of it: a
    // nested count is a population beneath one exact cell, counted in an axis
    // word the contract already knows. Naming Paimon's level here would make
    // the next format's count a decoder change rather than a projection.
    const counted = (nestedCount: unknown, overrides: Record<string, unknown> = {}) =>
      normalizeQuickLookAccount(account({
        cells: [{ ...account().cells[0], nestedCount }],
        ...overrides,
      }));

    expect(counted({ kind: "page", count: 1 }).cells[0]?.nestedCount)
      .toEqual({ kind: "page", count: 1 });
    expect(counted({ kind: "level", count: 1 }).cells[0]?.nestedCount)
      .toEqual({ kind: "level", count: 1 });
    // A cell that holds nothing counts nothing, which is a reading rather than
    // an absence, so both zeroes decode together.
    expect(normalizeQuickLookAccount(account({
      cells: [{
        ...account().cells[0],
        load: { bytes: 0, records: 0, deleteRecords: null, leaves: 0 },
        nestedCount: { kind: "level", count: 0 },
      }],
      coverage: { kind: "complete", leaves: 0 },
    })).cells[0]?.nestedCount).toEqual({ kind: "level", count: 0 });
    // A cell with no such reading carries no field for one.
    expect(normalizeQuickLookAccount(account()).cells[0]?.nestedCount).toBeUndefined();

    // An axis word nobody defined has no catalog key, so it would print
    // nothing at all.
    expect(() => counted({ kind: "lsm", count: 1 })).toThrow();
    expect(() => counted({ count: 1 })).toThrow();
    // A population beneath a cell cannot exceed the leaves the cell holds, and
    // cannot be zero where the cell holds leaves or non-zero where it holds
    // none: either way the count and the load describe two different cells.
    expect(() => counted({ kind: "level", count: 2 })).toThrow(/exact cell/);
    expect(() => counted({ kind: "level", count: 0 })).toThrow(/exact cell/);
    expect(() => counted({ kind: "level", count: -1 })).toThrow();
    expect(() => counted({ kind: "level", count: 0.5 })).toThrow();
    expect(() => counted({ kind: "level", count: "1" })).toThrow();
  });

  test("rejects a nested population on a cell that stands for more than one node", () => {
    // A cell with no identity is a reading of several nodes — a fold, or two
    // of the format's own nodes at one crossing — and a distinct population is
    // neither summed nor inherited from one of them.
    expect(() => normalizeQuickLookAccount(account({
      cells: [{ ...account().cells[0], identity: null, nestedCount: { kind: "level", count: 1 } }],
    }))).toThrow(/exact cell/);

    // The same rule read off the heads: a range on either axis takes the count
    // with it, however exact the cell beneath it looks.
    expect(() => normalizeQuickLookAccount(account({
      rows: [head("rows:0-3", "#0–#3", { folded: 4 })],
      cells: [{ ...account().cells[0], nestedCount: { kind: "level", count: 1 } }],
    }))).toThrow(/folded/);
    expect(() => normalizeQuickLookAccount(account({
      columns: [head("columns:0-3", "a–d", { folded: 4 })],
      cells: [{ ...account().cells[0], nestedCount: { kind: "level", count: 1 } }],
    }))).toThrow(/folded/);
  });

  test("rejects a ribbon on a layer beneath the target", () => {
    expect(() => normalizeQuickLookAccount(account({
      subject: { kind: "parquetRowGroup", rowGroup: 2 },
      ribbon: [{
        key: "footer",
        kind: "footer",
        label: "Footer",
        lead: "2.6",
        bytes: 12,
        members: [],
        chain: true,
      }],
    }))).toThrow();
  });

  test("rejects an account that claims an origin it cannot have", () => {
    expect(() => normalizeQuickLookAccount(account({ provenance: "sourceArtifact" })))
      .toThrow();
  });

  /**
   * A narrowed target's two extra readings (ADR-0087, Phase 13): what the
   * filter kept, and the WHOLE target's scale the picture is coloured on. Both
   * are readings of a subject the reader narrowed, so neither may arrive on a
   * subject that asked for no filter — an unfiltered picture coloured against a
   * scale nothing on screen is part of would misstate every ratio it draws.
   */
  describe("a narrowed target", () => {
    const narrowed = (overrides: Record<string, unknown> = {}) => account({
      subject: { kind: "target", rowFilter: "vendor" },
      rowFilter: { text: "vendor", matched: 1, of: 12 },
      scale: {
        load: { bytes: 320, records: 80, deleteRecords: null, leaves: 20 },
        crossings: 20,
      },
      ...overrides,
    });

    test("carries the filter and the scale the subject asked for", () => {
      const drawn = normalizeQuickLookAccount(narrowed());
      expect(drawn.subject).toEqual({ kind: "target", rowFilter: "vendor" });
      expect(drawn.rowFilter).toEqual({ text: "vendor", matched: 1, of: 12 });
      expect(drawn.scale?.crossings).toBe(20);
      // An unfiltered account states neither, and the fields are absent rather
      // than null: the account this contract published before filters existed.
      const whole = normalizeQuickLookAccount(account());
      expect(whole.rowFilter).toBeUndefined();
      expect(whole.scale).toBeUndefined();
    });

    test("refuses a filter or a scale the subject cannot own", () => {
      // Neither reading without a narrowed subject …
      expect(() => normalizeQuickLookAccount(narrowed({ subject: { kind: "target" } })))
        .toThrow();
      // … and never one of the two alone: they are one reading of one subject.
      expect(() => normalizeQuickLookAccount(narrowed({ scale: null }))).toThrow();
      expect(() => normalizeQuickLookAccount(narrowed({ rowFilter: null }))).toThrow();
      // The text has to be the one the subject asked for, trimmed.
      expect(() => normalizeQuickLookAccount(narrowed({
        rowFilter: { text: "vendors", matched: 1, of: 12 },
      }))).toThrow();
      expect(normalizeQuickLookAccount(narrowed({
        subject: { kind: "target", rowFilter: " vendor " },
      })).rowFilter?.text).toBe("vendor");
      // An empty filter is not a narrower subject at all.
      expect(() => normalizeQuickLookAccount(account({
        subject: { kind: "target", rowFilter: "   " },
      }))).toThrow();
      expect(() => normalizeQuickLookAccount(account({
        subject: { kind: "target", rowFilter: "x".repeat(QUICK_LOOK_LIMITS.rowFilterBytes + 1) },
      }))).toThrow();
    });

    test("refuses counts and a scale the drawn rows disagree with", () => {
      expect(() => normalizeQuickLookAccount(narrowed({
        rowFilter: { text: "vendor", matched: 13, of: 12 },
      }))).toThrow();
      // The drawn rows ARE the members that matched, one range at a time: this
      // account draws one unfolded row, so it matched exactly one member.
      expect(() => normalizeQuickLookAccount(narrowed({
        rowFilter: { text: "vendor", matched: 2, of: 12 },
      }))).toThrow();
      expect(normalizeQuickLookAccount(narrowed({
        rows: [head("rows:0-4", "#0 → #4", { folded: 5, identity: null })],
        rowFilter: { text: "vendor", matched: 5, of: 12 },
      })).rowFilter?.matched).toBe(5);
      // The whole target holds the drawn one, on every declared reading and on
      // the crossings: fewer would make every ratio on screen larger than the
      // table it claims to be a share of.
      expect(() => normalizeQuickLookAccount(narrowed({ scale: {
        load: { bytes: 1, records: 80, deleteRecords: null, leaves: 20 },
        crossings: 20,
      } }))).toThrow();
      expect(() => normalizeQuickLookAccount(narrowed({ scale: {
        load: { bytes: 320, records: 80, deleteRecords: null, leaves: 20 },
        crossings: 0,
      } }))).toThrow();
      // A null-preserving scale is admitted: the whole target withheld a
      // reading one of its members never declared.
      expect(normalizeQuickLookAccount(narrowed({ scale: {
        load: { bytes: 320, records: null, deleteRecords: null, leaves: 20 },
        crossings: 20,
      } })).scale?.load.records).toBeNull();
    });

    test("refuses a head that does not weigh the cells the account draws", () => {
      // The margins rule (plan §6, Phase 2): a head carries no reading of its
      // own, so every margin is the null-preserving sum of the cells the
      // account DRAWS for it. A filter is where that is easiest to lose — the
      // column heads are all kept — and a column total of the whole table
      // beside a grid showing one row of it is the footer and the margin
      // disagreeing on one page.
      expect(() => normalizeQuickLookAccount(narrowed({
        columns: [head("column:0", "vendor_id", {
          load: { bytes: 320, records: 80, deleteRecords: null, leaves: 20 },
        })],
      }))).toThrow();
      expect(() => normalizeQuickLookAccount(narrowed({
        rows: [head("row:0", "#0", {
          load: { bytes: 320, records: 80, deleteRecords: null, leaves: 20 },
        })],
      }))).toThrow();
      // A column no surviving row crossed weighs the empty sum — a declared
      // zero, because "nothing crossed here" is a reading.
      expect(normalizeQuickLookAccount(narrowed({
        columns: [
          head("column:0", "vendor_id"),
          head("column:1", "fare", {
            load: { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 },
          }),
        ],
      })).columns[1].load).toEqual({ bytes: 0, records: 0, deleteRecords: 0, leaves: 0 });
      // A null-preserving margin is admitted: this cell declares no delete
      // count, so its column cannot state one either.
      expect(normalizeQuickLookAccount(narrowed({
        columns: [head("column:0", "vendor_id", {
          load: { bytes: 16, records: 4, deleteRecords: null, leaves: 1 },
        })],
      })).columns[0].load.deleteRecords).toBeNull();
    });

    test("states the filter on a refusal, which is the exit past the bounds", () => {
      // The bounds are computed on the rows that matched, so a table whose
      // whole `all` is refused can still be narrowed into one — and a refusal
      // of the narrowed subject still says which subject it is of.
      const refused = normalizeQuickLookAccount(narrowed({
        detail: "all",
        rows: [],
        columns: [],
        cells: [],
        coverage: { kind: "notRetained", axis: "rows", attempted: 4_000, limit: 2_048 },
      }));
      expect(refused.rowFilter?.matched).toBe(1);
      expect(refused.coverage).toEqual({
        kind: "notRetained",
        axis: "rows",
        attempted: 4_000,
        limit: 2_048,
      });
    });
  });
});

describe("the Quick Look account key", () => {
  const target: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };

  test("separates subjects, details and member files", () => {
    expect(quickLookKey(target))
      .toBe(quickLookKey({ subject: { kind: "target" }, detail: "folded" }));
    expect(quickLookKey({ subject: { kind: "parquetRowGroup", rowGroup: 1 }, detail: "folded" }))
      .not.toBe(quickLookKey({
        subject: { kind: "parquetRowGroup", rowGroup: 2 },
        detail: "folded",
      }));
    expect(quickLookKey({
      subject: { kind: "parquetColumnChunk", rowGroup: 1, column: 2 },
      detail: "folded",
    })).not.toBe(quickLookKey({
      subject: { kind: "parquetColumnChunk", rowGroup: 2, column: 1 },
      detail: "folded",
    }));
    expect(quickLookKey(target)).not.toBe(quickLookKey(target, "file-a"));
    expect(quickLookKey(target, "file-a")).not.toBe(quickLookKey(target, "file-b"));
    // The two states of one subject are two accounts, held at once so the
    // reader can be handed the elided picture back without a second projection.
    expect(quickLookKey(target)).not.toBe(quickLookKey({ ...target, detail: "all" }));
  });

  test("gives a narrowed target its own pair of accounts", () => {
    // A filter names a SUBJECT (Phase 13, V1), so it is part of the key: the
    // narrowed subject has its own folded and `all` pair, its own remembered
    // expansion, and it cannot be handed the whole target's account by mistake.
    const narrowed: QuickLookRequest = {
      subject: { kind: "target", rowFilter: "east" },
      detail: "folded",
    };
    expect(quickLookKey(narrowed)).not.toBe(quickLookKey(target));
    expect(quickLookKey(narrowed))
      .not.toBe(quickLookKey({ ...narrowed, detail: "all" }));
    expect(quickLookKey(narrowed)).not.toBe(quickLookKey({
      subject: { kind: "target", rowFilter: "west" },
      detail: "folded",
    }));
    // The trim decides identity, because it decides which subject was asked
    // for: two keys for one picture would project it twice.
    expect(quickLookKey({
      subject: { kind: "target", rowFilter: " east " },
      detail: "folded",
    })).toBe(quickLookKey(narrowed));
    // Length-prefixed like every other variable-length part, so a filter that
    // contains the grammar cannot collide with another subject's key.
    expect(quickLookKey({
      subject: { kind: "target", rowFilter: "a|target|folded" },
      detail: "folded",
    })).not.toBe(quickLookKey({
      subject: { kind: "target", rowFilter: "a" },
      detail: "folded",
    }));
  });

  test("cannot be collided by a reference that contains the separator", () => {
    // A File Reference is an opaque string this module does not own the grammar
    // of, so every variable-length part is length-prefixed rather than
    // delimited.
    expect(quickLookKey(target, "a|target|folded")).not.toBe(quickLookKey(target, "a"));
  });
});

describe("the Browser Mock Quick Look account", () => {
  const sessionId = mockOverview.sessionId;

  test("folds a 320 Row Group fixture, and draws every one of them on demand", async () => {
    const drawn = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "target" },
      detail: "folded",
    });

    expect(drawn.detail).toBe("folded");
    expect(drawn.rowKind).toBe("rowGroup");
    expect(drawn.columnKind).toBe("column");
    expect(drawn.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    // A short axis folds nothing at all, so every column head is a leaf column
    // and every one of them opens its own Schema field page (Phase 10).
    expect(drawn.columns).toHaveLength(mockOverview.leafColumnCount);
    expect(drawn.columns.every((column) => column.folded === null)).toBe(true);
    expect(drawn.columns.map((column) => column.identity)).toEqual(
      drawn.columns.map((column, ordinal) => ({
        kind: "parquetColumn",
        column: ordinal,
        fieldId: column.label,
      })),
    );
    expect(drawn.cells).toHaveLength(
      QUICK_LOOK_LIMITS.foldedRows * mockOverview.leafColumnCount,
    );
    // Every drawn row stands for several Row Groups, so none of them carries a
    // single Row Group's address and none of them opens anything.
    expect(drawn.rows.every((row) => row.folded !== null && row.identity === null)).toBe(true);
    expect(drawn.rows.reduce((total, row) => total + (row.folded ?? 1), 0))
      .toBe(mockOverview.rowGroupCount);
    expect(drawn.notes)
      .toContain(`${mockOverview.rowGroupCount} Row Groups folded into 24 ranges`);
    // The lineage is not the picture: it belongs to the target in both states.
    expect(drawn.ribbon?.map((item) => item.kind))
      .toEqual(["footer", "columnIndex", "offsetIndex", "bloomFilters"]);
    expect(drawn.coverage.kind).toBe("complete");

    const all = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "target" },
      detail: "all",
    });

    expect(all.detail).toBe("all");
    expect(all.rows).toHaveLength(mockOverview.rowGroupCount);
    // Nothing is elided, so every head is a node with its own address.
    expect(all.rows.every((row) => row.folded === null && row.identity !== null)).toBe(true);
    expect(all.ribbon?.map((item) => item.kind)).toEqual(drawn.ribbon?.map((item) => item.kind));

    // The fold hides members of the picture and never a reading: both states
    // weigh the same layer.
    const weigh = (rows: typeof all.rows) =>
      rows.reduce((total, row) => total + row.load.bytes, 0);
    expect(weigh(drawn.rows)).toBe(weigh(all.rows));
    expect(drawn.columns.map((column) => column.load.bytes))
      .toEqual(all.columns.map((column) => column.load.bytes));
  });

  test("draws one Row Group as its Column Chunks crossed with page positions", async () => {
    const account = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "parquetRowGroup", rowGroup: 0 },
      detail: "folded",
    });

    expect(account.rowKind).toBe("column");
    expect(account.columnKind).toBe("pagePosition");
    expect(account.leafKind).toBe("page");
    expect(account.rows).toHaveLength(mockOverview.leafColumnCount);
    expect(account.columns[0]?.label).toBe("dict");
    expect(account.cells.every((cell) => cell.identity?.kind === "parquetPage")).toBe(true);
    // A layer beneath the target inherits no lineage.
    expect(account.ribbon).toBeNull();
  });

  test("draws one Column Chunk as a single row of its own Pages", async () => {
    const account = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "parquetColumnChunk", rowGroup: 0, column: 6 },
      detail: "folded",
    });

    expect(account.rows).toHaveLength(1);
    expect(account.rows[0]?.identity)
      .toEqual({ kind: "parquetColumnChunk", rowGroup: 0, column: 6 });
    expect(account.cells.length).toBeGreaterThan(0);
  });

  test("rejects a subject the Session's format cannot own", async () => {
    await expect(inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "orcStripe", stripe: 0 },
      detail: "folded",
    })).rejects.toThrow();
  });

  test("sends a Paimon Session's target and its layers to the Paimon projection", async () => {
    // The seam, not the shapes: a Session whose target is a table has to reach
    // its own format's accounts, for the whole table and for a node beneath it
    // alike. What those accounts contain is `quick-look-paimon.test.tsx`.
    const picked = await inspectorApi.pickPaimonTable("open-request-quick-look-paimon");
    const overview = picked.file;
    if (!overview || overview.targetKind !== "paimonTable") {
      throw new Error("the browser preview should open a Paimon table");
    }

    const account = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      { subject: { kind: "target" }, detail: "folded" },
    );
    expect(account.subject).toEqual({ kind: "target" });
    expect(account.rowKind).toBe("partition");

    const partition = account.rows[0]?.identity;
    if (partition?.kind !== "paimonPartition") {
      throw new Error("the first row should be a partition");
    }
    const layout = await inspectorApi.getQuickLookAccount(overview.sessionId, {
      subject: { kind: "paimonPartition", partitionReference: partition.partitionReference },
      detail: "folded",
    });
    expect(layout.subject).toEqual({
      kind: "paimonPartition",
      partitionReference: partition.partitionReference,
    });
    expect(layout.coverage.kind).toBe("complete");
  });

  test("narrows every format's target through one shared transform", async () => {
    // The wire is format-neutral even though only Paimon's card offers the
    // control today (Phase 13, V3), and the mock mirrors the native rule
    // through ONE transform: eight copies of it is eight chances for a filtered
    // picture to be coloured against its own subset in one format and against
    // the table in another.
    const narrowed = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "target", rowFilter: "vendor" },
      detail: "all",
    });
    const whole = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "target" },
      detail: "all",
    });
    expect(narrowed.rows.length).toBeLessThan(whole.rows.length);
    expect(narrowed.rows.every((row) => row.label.toLowerCase().includes("vendor")))
      .toBe(true);
    // Every column head survives, so a column keeps its place as the reader
    // types, and the scale is the whole target's.
    expect(narrowed.columns.map((column) => column.key))
      .toEqual(whole.columns.map((column) => column.key));
    expect(narrowed.rowFilter).toEqual({
      text: "vendor",
      matched: narrowed.rows.length,
      of: whole.rows.length,
    });
    expect(narrowed.scale?.crossings).toBe(whole.cells.length);
    expect(narrowed.scale?.load.bytes)
      .toBe(whole.cells.reduce((total, cell) => total + cell.load.bytes, 0));
    // And the folded state of the same narrowed subject is its own account.
    const folded = await inspectorApi.getQuickLookAccount(sessionId, {
      subject: { kind: "target", rowFilter: "vendor" },
      detail: "folded",
    });
    expect(folded.detail).toBe("folded");
    expect(folded.rowFilter).toEqual(narrowed.rowFilter);
  });

  test("decodes every Browser Mock account through the strict decoder", async () => {
    // The mock and the native projection publish the same contract, so the
    // fixtures are held to the decoder that will police the real payloads —
    // and to the bounds of their own state of detail.
    for (
      const request of [
        { subject: { kind: "target" }, detail: "folded" },
        { subject: { kind: "target" }, detail: "all" },
        { subject: { kind: "target", rowFilter: "vendor" }, detail: "folded" },
        { subject: { kind: "target", rowFilter: "vendor" }, detail: "all" },
        { subject: { kind: "parquetRowGroup", rowGroup: 3 }, detail: "folded" },
        { subject: { kind: "parquetRowGroup", rowGroup: 3 }, detail: "all" },
        { subject: { kind: "parquetColumnChunk", rowGroup: 3, column: 0 }, detail: "folded" },
      ] satisfies QuickLookRequest[]
    ) {
      const drawn = await inspectorApi.getQuickLookAccount(mockOverview.sessionId, request);
      expect(normalizeQuickLookAccount(JSON.parse(JSON.stringify(drawn)))).toEqual(drawn);
    }
  });
});
