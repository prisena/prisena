import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  PaimonDataFilePanel,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { evidenceMagnitude } from "../src/components/primitives/structureEvidence";
import { I18nProvider } from "../src/i18n";
import { makeMockPaimonEntries, mockPaimonOverview } from "../src/mockData";
import type { PaimonInspectorActions } from "../src/types";

/** The one mock entry that reports deletes, so shares have something to mark. */
const entry = makeMockPaimonEntries("mf-0")[2];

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

describe("Paimon snapshot ledger", () => {
  test("splits the snapshot's declarations into three labelled row groups", () => {
    const markup = renderSnapshot();

    expect(markup).toContain("structure-ledger");
    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(3);
    expect(markup).toContain('scope="rowgroup"');
    expect(markup).toContain(">Identity</strong>");
    expect(markup).toContain(">Commit</strong>");
    expect(markup).toContain(">Records</strong>");
  });

  test("spans each group label across exactly its own rows", () => {
    const markup = renderSnapshot();
    const spans = [...markup.matchAll(/scope="rowgroup" rowspan="(\d+)"/gi)]
      .map((match) => Number(match[1]));

    expect(spans).toEqual([3, 4, 3]);
  });

  test("marks delta against total, and total as the scale rather than a reading", () => {
    const markup = renderSnapshot();
    const total = mockPaimonOverview.totalRecordCount ?? 0;
    const delta = mockPaimonOverview.deltaRecordCount ?? 0;
    const share = ((delta / total) * 100).toFixed(1);

    expect(markup).toContain("structure-ledger__mark is-basis");
    expect(markup).toContain(`${share}% of the declared total`);
  });

  test("leaves a number that is a share of nothing unmarked", () => {
    const markup = renderSnapshot();
    const schemaRow = rowMarkup(markup, "Schema ID");
    const deltaRow = rowMarkup(markup, "Delta records");

    expect(schemaRow).not.toContain("structure-ledger__mark");
    expect(deltaRow).toContain("structure-ledger__mark");
  });

  test("draws nothing for a zero share, since a mark would read as a small presence", () => {
    // The mock table sets `changelog-producer` to `none`, so this count is a
    // real zero rather than an unusually small number.
    expect(mockPaimonOverview.changelogRecordCount).toBe(0);

    const changelogRow = rowMarkup(renderSnapshot(), "Changelog records");

    expect(changelogRow).toContain(">0</td>");
    expect(changelogRow).not.toContain("structure-ledger__mark");
    expect(changelogRow).not.toContain("of the declared total");
  });

  test("keeps every declaration the flat list carried", () => {
    const markup = renderSnapshot();

    for (const term of [
      "Snapshot ID",
      "Schema ID",
      "Format version",
      "Commit kind",
      "Commit user",
      "Commit identifier",
      "Committed at",
      "Total records",
      "Delta records",
      "Changelog records",
    ]) {
      expect(markup).toContain(`>${term}</th>`);
    }
  });
});

describe("Paimon data file ledger", () => {
  test("groups the entry's declarations and its key evidence", () => {
    const markup = renderDataFile();

    expect(markup.match(/structure-ledger__group is-/g)).toHaveLength(2);
    expect(markup).toContain(">Data file</strong>");
    expect(markup).toContain(">Keys and indexes</strong>");
  });

  test("marks deletes against the file's rows and the index against its bytes", () => {
    const markup = renderDataFile();
    const deletes = rowMarkup(markup, "Delete rows");
    const index = rowMarkup(markup, "Embedded index");
    const share = (((entry.deleteRowCount ?? 0) / entry.rowCount) * 100).toFixed(1);

    expect(deletes).toContain("structure-ledger__mark");
    expect(deletes).toContain(`${share}% of the declared total`);
    expect(index).toContain("structure-ledger__mark");
  });

  test("bounds a share too small to state at the display precision", () => {
    // 96 B against 640 KiB rounds to 0.0%, but the mark is still drawn. A
    // reader told "0.0%" would expect nothing there.
    const index = rowMarkup(renderDataFile(), "Embedded index");

    expect(index).toContain("less than 0.1% of the declared total");
    expect(index).not.toContain(">0.0% of the declared total");
  });

  test("keeps the file's size and row count free of decorative scale lines", () => {
    const markup = renderDataFile();

    expect(rowMarkup(markup, "Size")).not.toContain("structure-ledger__mark");
    expect(rowMarkup(markup, "Rows")).not.toContain("structure-ledger__mark");
  });

  test("keeps the thousands separators the definition list had", () => {
    const markup = renderDataFile();

    expect(rowMarkup(markup, "Sequence range")).toContain("2,000 – 2,999");
  });

  test("leaves an ordinal unmarked, because it is a share of nothing", () => {
    const markup = renderDataFile();

    // A bucket index, an LSM level and a key-bound width are numbers that
    // belong to no whole. Scaling them would encode an invented ceiling.
    for (const term of ["Bucket", "Level", "Min key bytes", "Max key bytes", "Schema ID"]) {
      expect(rowMarkup(markup, term)).not.toContain("structure-ledger__mark");
    }
  });

  test("keeps the drill-in action outside the ledger", () => {
    const markup = renderDataFile();

    expect(markup).toContain("drill-in-state");
    expect(markup.indexOf("drill-in-state")).toBeGreaterThan(markup.indexOf("structure-ledger"));
  });

  test("presents an unavailable file layout as one compact capability row", () => {
    const markup = renderDataFile({
      ...entry,
      fileFormat: "orc",
      drillIn: {
        status: "notImplemented",
        reason: "Opening this ORC file's structure is outside this slice.",
      },
    });

    expect(markup).toContain('class="paimon-data-file__structure"');
    expect(markup).toContain('class="drill-in-state is-unavailable"');
    expect(markup).toContain("Not implemented in this slice");
    expect(markup).toContain("Opening this ORC file&#x27;s structure is outside this slice.");
  });
});

function renderDataFile(subject = entry) {
  return renderToStaticMarkup(
    <I18nProvider>
      <PaimonDataFilePanel entry={subject} actions={renderOnlyActions} />
    </I18nProvider>,
  );
}

/**
 * Static markup never fires a handler, so a render test only needs the action
 * members to exist. A Proxy supplies them without pinning the full interface,
 * which would make this test fail for reasons that have nothing to do with it.
 */
const renderOnlyActions = new Proxy({}, {
  get: () => async () => undefined,
}) as unknown as PaimonInspectorActions;

function renderSnapshot() {
  return renderToStaticMarkup(
    <I18nProvider>
      <PaimonSnapshotPanel overview={mockPaimonOverview} />
    </I18nProvider>,
  );
}

/** The `<tr>` whose row header is `term`, so a row can be asserted in isolation. */
function rowMarkup(markup: string, term: string) {
  const anchor = markup.indexOf(`>${term}</th>`);
  expect(anchor).toBeGreaterThanOrEqual(0);
  const start = markup.lastIndexOf("<tr", anchor);
  const end = markup.indexOf("</tr>", anchor);
  return markup.slice(start, end);
}
