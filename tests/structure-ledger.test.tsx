import { describe, expect, test } from "bun:test";
import { AccountFacts, FactsLayoutScope, StructureLedger } from "../src/components/primitives/StructureLedger";
import {
  evidenceMagnitude,
  type EvidenceGroup,
} from "../src/components/primitives/structureEvidence";
import { englishMarkup } from "./markupQueries";

describe("structure evidence magnitude", () => {
  test("has no magnitude until the caller declares the whole", () => {
    expect(evidenceMagnitude({ kind: "count", value: 4 })).toBeNull();
    expect(evidenceMagnitude({ kind: "bytes", value: 96 })).toBeNull();
  });

  test("never marks a reading that is not a quantity", () => {
    expect(evidenceMagnitude({ kind: "text", value: "COMPACT" })).toBeNull();
    expect(evidenceMagnitude({ kind: "code", value: "main" })).toBeNull();
    expect(evidenceMagnitude({ kind: "chips", values: ["COMPACT"] })).toBeNull();
    expect(evidenceMagnitude({ kind: "missing", label: "Not reported" })).toBeNull();
  });

  test("separates a part from the whole it is measured against", () => {
    expect(evidenceMagnitude({ kind: "count", value: 2_140, of: 148_320 }))
      .toEqual({ fraction: 2_140 / 148_320, isBasis: false });
    expect(evidenceMagnitude({ kind: "count", value: 148_320, of: 148_320 }))
      .toEqual({ fraction: 1, isBasis: true });
  });

  test("refuses a whole that cannot scale anything", () => {
    expect(evidenceMagnitude({ kind: "count", value: 5, of: 0 })).toBeNull();
    expect(evidenceMagnitude({ kind: "count", value: 5, of: -10 })).toBeNull();
    expect(evidenceMagnitude({ kind: "bytes", value: 5, of: Number.NaN })).toBeNull();
  });

  test("clamps a part that exceeds its declared whole", () => {
    expect(evidenceMagnitude({ kind: "count", value: 200, of: 100 })?.fraction).toBe(1);
    expect(evidenceMagnitude({ kind: "count", value: -5, of: 100 })?.fraction).toBe(0);
  });
});

/**
 * A Column Chunk's declarations mix every reading the ledger has to render —
 * parts of a whole, ordinals that are parts of nothing, and a share too small
 * to state — so they are the fixture for its marking rules. The groups are
 * built here rather than imported: the marking rules belong to the ledger, not
 * to any one page that happens to use it.
 */
interface ChunkFixture {
  path: string;
  compressedBytes: number;
  values: number;
  nullValues: number;
  rowGroup: number;
  column: number;
  statistics: string | null;
  minValueBytes: number;
  maxValueBytes: number;
  columnIndexBytes: number;
}

const chunk: ChunkFixture = {
  path: "trip.fare_amount",
  compressedBytes: 640 * 1_024,
  values: 12_060,
  nullValues: 1_206,
  rowGroup: 3,
  column: 7,
  statistics: "min 0.00 · max 912.40",
  minValueBytes: 8,
  maxValueBytes: 8,
  columnIndexBytes: 96,
};

describe("Column Chunk ledger", () => {
  test("groups the chunk's declarations and its index evidence", () => {
    const markup = renderChunk();

    expect(markup.match(/scope="rowgroup"/g)).toHaveLength(2);
    expect(markup).toContain(">Column Chunk</strong>");
    expect(markup).toContain(">Statistics and indexes</strong>");
  });

  test("marks nulls against the chunk's values and the index against its bytes", () => {
    const markup = renderChunk();
    const nulls = rowMarkup(markup, "Null values");
    const index = rowMarkup(markup, "Column index");
    const share = ((chunk.nullValues / chunk.values) * 100).toFixed(1);

    expect(nulls).toContain(`${share}% of the declared total`);
    expect(index).toContain("of the declared total");
  });

  test("bounds a share too small to state at the display precision", () => {
    // 96 B against 640 KiB rounds to 0.0%, but the mark is still drawn. A
    // reader told "0.0%" would expect nothing there.
    const index = rowMarkup(renderChunk(), "Column index");

    expect(index).toContain("less than 0.1% of the declared total");
    expect(index).not.toContain(">0.0% of the declared total");
  });

  test("keeps the chunk's size, value count and ordinals free of decorative scale lines", () => {
    const markup = renderChunk();

    expect(rowMarkup(markup, "Compressed")).not.toContain("structure-ledger__mark");
    expect(rowMarkup(markup, "Values")).not.toContain("structure-ledger__mark");
    // A Row Group ordinal, a leaf column ordinal and a statistics width are
    // numbers that belong to no whole. Scaling them would encode an invented
    // ceiling.
    for (const term of ["Row Group", "Leaf column", "Min value bytes", "Max value bytes"]) {
      expect(rowMarkup(markup, term)).not.toContain("structure-ledger__mark");
    }
  });

  test("keeps the thousands separators the definition list had", () => {
    const markup = renderChunk();

    expect(rowMarkup(markup, "Values")).toContain("12,060");
  });

  test("spells an absent declaration as absence rather than as zero", () => {
    const markup = renderChunk({ ...chunk, statistics: null });
    const statistics = rowMarkup(markup, "Statistics");

    expect(statistics).toContain("structure-ledger__missing");
    expect(statistics).toContain("Not reported");
    expect(statistics).not.toContain("structure-ledger__mark");
  });

  test("marks the whole as the scale rather than a reading, and a zero share not at all", () => {
    const markup = englishMarkup(
      <AccountFacts
        label="Values"
        rows={[
          { term: "Values", value: { kind: "count", value: chunk.values, of: chunk.values } },
          { term: "Null values", value: { kind: "count", value: 0, of: chunk.values } },
        ]}
      />,
    );

    expect(rowMarkup(markup, "Values")).toContain("structure-ledger__mark is-basis");
    // A zero share draws nothing: a mark would read as a small presence.
    const nulls = rowMarkup(markup, "Null values");
    expect(nulls).toContain(">0</td>");
    expect(nulls).not.toContain("structure-ledger__mark");
    expect(nulls).not.toContain("of the declared total");
  });
});

describe("a spec line's facts", () => {
  const rows = [
    { term: "Values", rank: "lead" as const, value: { kind: "count" as const, value: 500 } },
    { term: "Null values", value: { kind: "count" as const, value: 125, of: 500 } },
    { term: "Row Group", rank: "trace" as const, value: { kind: "count" as const, value: 0 } },
  ];

  test("draws the same facts as name–value pairs on a page and as a ledger elsewhere", () => {
    const line = englishMarkup(
      <FactsLayoutScope layout="line"><AccountFacts label="Values" rows={rows} /></FactsLayoutScope>,
    );
    // A description list, not a restyled table: a line has no columns.
    expect(line).toContain('<dl class="account-facts is-line" aria-label="Values">');
    expect(line).not.toContain("<table");
    // One line a fact: a reading too long for it ends in an ellipsis, its
    // words its tooltip (ADR-0175).
    expect(line).toContain('<div class="account-fact is-rank-lead"><dt class="account-fact__term">Values</dt><dd class="account-fact__value" title="500">500</dd></div>');
    expect(line).toContain('<div class="account-fact is-rank-trace">');
    // Outside a page the account is still the ledger.
    expect(englishMarkup(<AccountFacts label="Values" rows={rows} />)).toContain("<table");
  });

  test("keeps a share in words and leaves its mark with the ledger", () => {
    const line = englishMarkup(
      <FactsLayoutScope layout="line"><AccountFacts label="Values" rows={rows} /></FactsLayoutScope>,
    );
    // A mark compares a value with the column it ends on, and a line has none.
    expect(line).not.toContain("structure-ledger__mark");
    expect(line).toContain('125<span class="visually-hidden">25.0% of the declared total</span>');
  });
});

function renderChunk(subject = chunk) {
  return englishMarkup(
    <StructureLedger
      label={`Declarations for Column Chunk ${subject.path}`}
      groups={chunkGroups(subject)}
    />,
  );
}

function chunkGroups(subject: ChunkFixture): EvidenceGroup[] {
  return [
    {
      id: "parquet-column-chunk",
      icon: "columnChunk",
      tone: "level-2",
      title: "Column Chunk",
      subtitle: "Every field this Column Chunk declares",
      rows: [
        { term: "Column", rank: "lead", value: { kind: "code", value: subject.path } },
        { term: "Codec", value: { kind: "chips", values: ["ZSTD"] } },
        { term: "Compressed", value: { kind: "bytes", value: subject.compressedBytes } },
        { term: "Values", value: { kind: "count", value: subject.values } },
        {
          term: "Null values",
          value: { kind: "count", value: subject.nullValues, of: subject.values },
        },
        { term: "Row Group", rank: "trace", value: { kind: "count", value: subject.rowGroup } },
        { term: "Leaf column", rank: "trace", value: { kind: "count", value: subject.column } },
      ],
    },
    {
      id: "parquet-column-chunk-indexes",
      icon: "schema",
      tone: "schema",
      title: "Statistics and indexes",
      subtitle: "Raw bytes, not decoded values",
      rows: [
        {
          term: "Statistics",
          rank: "lead",
          value: subject.statistics === null
            ? { kind: "missing", label: "Not reported" }
            : { kind: "code", value: subject.statistics },
        },
        { term: "Min value bytes", value: { kind: "count", value: subject.minValueBytes } },
        { term: "Max value bytes", value: { kind: "count", value: subject.maxValueBytes } },
        {
          term: "Column index",
          value: { kind: "bytes", value: subject.columnIndexBytes, of: subject.compressedBytes },
        },
      ],
    },
  ];
}

/** The `<tr>` whose row header is `term`, so a row can be asserted in isolation. */
function rowMarkup(markup: string, term: string) {
  const anchor = markup.indexOf(`>${term}</th>`);
  expect(anchor).toBeGreaterThanOrEqual(0);
  const start = markup.lastIndexOf("<tr", anchor);
  const end = markup.indexOf("</tr>", anchor);
  return markup.slice(start, end);
}
