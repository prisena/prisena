import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import {
  PaimonQuickLookCard,
  paimonPictureInfo,
} from "../src/components/paimon/PaimonQuickLookCard";
import {
  buildQuickLookLut,
  fillAt,
  QUICK_LOOK_COLUMN_EXPANDED_CAP,
  QUICK_LOOK_EVEN_POSITION,
  QUICK_LOOK_ROW_HEAD_TRACK,
  quickLookColumnTracks,
  readQuickLookRamp,
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { createFormatters } from "../src/format";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import { mockPaimonOverview } from "../src/mockData";
import { stylesheet as styles } from "./stylesheet";
import type {
  PaimonAccountPageRequest,
  QuickLookAccount,
  QuickLookCell,
  QuickLookLoad,
  QuickLookRequest,
} from "../src/types";

/** The catalog as the card reads it, for the ⓘ sentences a popover never renders. */
const translate = ((key, params) => {
  let text: string = en[key];
  for (const [name, value] of Object.entries(params ?? {})) {
    text = text.replaceAll(`{${name}}`, String(value));
  }
  return text;
}) as QuickLookTranslate;

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserPaimonQuickLookAccount(mockPaimonOverview, targetRequest);
const coordinate = target.cells.find((cell) => cell.load.leaves > 0)!.identity;
if (coordinate?.kind !== "paimonBucket") throw new Error("expected retained bucket");
const bucket = browserPaimonQuickLookAccount(mockPaimonOverview, {
  subject: { kind: "paimonBucket", bucketCoordinateReference: coordinate.bucketCoordinateReference },
  detail: "all",
});

function render(
  account: QuickLookAccount,
  pendingFilePage: PaimonAccountPageRequest | null = null,
  hoverKey: string | null = null,
  /**
   * What the Tab holds in the partition filter, and whether the host offers
   * one at all: a card whose host passes no `onRowFilter` draws no control,
   * which is how a bucket's own card gets none (Phase 13, V5).
   */
  rowFilter: string | null = "",
): string {
  const request = { subject: account.subject, detail: account.detail };
  return renderToStaticMarkup(
    <I18nProvider>
      <PaimonQuickLookCard
        subject={account.subject}
        folded={{ requestId: "fixture", request, data: account, loading: false, error: null }}
        all={null}
        expanded={false}
        onExpand={() => undefined}
        hoverKey={hoverKey}
        onHover={() => undefined}
        onDrill={() => undefined}
        rowFilter={rowFilter ?? undefined}
        onRowFilter={rowFilter === null ? undefined : () => undefined}
        filePage={null}
        pendingFilePage={pendingFilePage}
        filesError={null}
        onFilePage={() => undefined}
      />
    </I18nProvider>,
  );
}

/**
 * A retained account of `count` partitions, built out of the fixture's own
 * first row so that every head, cell and identity is the shape the decoder
 * admits. The `all` bounds are 2,048 rows and 32,768 cells, which is what
 * "large" means for a picture the retained arena could actually hand over.
 */
function partitions(count: number): QuickLookAccount {
  const template = target.rows[0];
  const row = target.cells.filter((cell) => cell.row === 0);
  const grown = {
    ...structuredClone(target),
    rows: Array.from({ length: count }, (_, index) => ({
      ...structuredClone(template),
      key: `partition:synthetic-${index}`,
      label: `region=r${index} / optional_region=NULL`,
      short: `region=r${index}`,
      identity: {
        kind: "paimonPartition" as const,
        partitionReference: `paimon-partition-synthetic-${index}`,
        label: `region=r${index} / optional_region=NULL`,
      },
    })),
    cells: Array.from({ length: count }, (_, index) => row.map((cell) => ({
      ...structuredClone(cell),
      row: index,
    }))).flat(),
  };
  return normalizeQuickLookAccount(grown);
}

/** The same load in every crossing: an evenly spread account reads as even. */
function evenAccount(): QuickLookAccount {
  const load = { bytes: 4096, records: 8, deleteRecords: 0, leaves: 2 };
  const grown = structuredClone(target) as QuickLookAccount;
  for (const head of [...grown.rows, ...grown.columns]) {
    head.load = { ...load, bytes: load.bytes * 2, records: load.records * 2, leaves: load.leaves * 2 };
  }
  grown.cells = grown.rows.flatMap((_, row) => grown.columns.map((__, column) => ({
    row,
    column,
    load: { ...load },
    identity: target.cells[0].identity,
    flags: [],
    nestedCount: { kind: "level" as const, count: 1 },
  })));
  return normalizeQuickLookAccount(grown);
}

describe("the Paimon matrix at the retained bounds", () => {
  test("prints the second in-cell line only where a track can carry one", () => {
    // The three readings are in the label at every width; the second line is
    // the wide density's, and the two halves of that rule live in two files.
    expect(render(target)).toContain('class="quick-look-cell__rest"');
    expect(styles).toMatch(/\.quick-look-cell__lead,\s*\.quick-look-cell__rest \{\s*display: none;/);
    expect(styles).toMatch(
      /\.quick-look-grid\[data-density="wide"\] \.quick-look-cell__rest \{\s*display: block;/,
    );
  });

  test("sizes its columns with the shared picture's own tracks", () => {
    const html = render(target);
    expect(html).toContain(
      `grid-template-columns:${quickLookColumnTracks(
        target.columns,
        new Set(),
        `${QUICK_LOOK_ROW_HEAD_TRACK.max}px`,
      )}`,
    );
    // Horizontal, uniform and ellipsized, with the whole name in `title` — the
    // rule the owner stated twice (ADR-0087, Phases 10 and 11). The head is the
    // shared one since Phase 13, so it names itself by its own verbatim label
    // and the axis word is the corner cell's, the grid's name and the tip's.
    // The label is `Bucket {id}` on the wire and the head prints its `short`
    // (Phase 13, V8), so the name a reader hears places the column and the
    // text a 32px track draws stays the bare id.
    expect(html).toContain('aria-label="Expand Bucket 0" title="Bucket 0"');
    expect(html).toContain('<span class="quick-look-head__label">0</span>');
    expect(html).toContain("Buckets →");
    expect(html).not.toContain("vertical-rl");
  });

  test("gives the row heads a fixed track, and the corner the gesture that widens it", () => {
    const html = render(partitions(2048));
    // Never content-sized in this picture: only the drawn rows have a content
    // width, so a `minmax` first track would resize the whole template as the
    // reader scrolls (Phase 13). The other two tracks keep their bounds.
    expect(html).toContain(`grid-template-columns:${QUICK_LOOK_ROW_HEAD_TRACK.max}px repeat(`);
    expect(html).not.toContain("grid-template-columns:minmax");
    // The corner is that track's control, built as a bucket head is built: the
    // cell itself, at the roving model's (−1, −1), naming the two axes and
    // stating the action it performs.
    expect(html).toContain('data-action="toggle-row-heads"');
    expect(html).toContain('data-matrix-row="-1" data-matrix-column="-1"');
    expect(html).toContain('aria-expanded="false" aria-label="Partitions by Buckets"');
    expect(html).toContain('title="Widen the Partitions column"');
    // The label itself is unchanged: one line, ellipsized, whole in `title`
    // and whole in the accessible name.
    expect(html).toContain('title="region=r0 / optional_region=NULL"');
    // The two widths the toggle moves between, as the template spells them.
    const wide = quickLookColumnTracks(
      target.columns,
      new Set(),
      `${QUICK_LOOK_COLUMN_EXPANDED_CAP}px`,
    );
    expect(wide.startsWith(`${QUICK_LOOK_COLUMN_EXPANDED_CAP}px `)).toBe(true);
    expect(wide).not.toContain("minmax(96px");
  });

  test("keeps the head row and the partition column addressable while it scrolls", () => {
    const html = render(target);
    // The one geometry ADR-0128's styling exception bought, asserted where it
    // is declared rather than in a screenshot.
    expect(html).toContain('class="quick-look-head"');
    expect(html).toContain('class="quick-look-rowhead is-drill"');
    expect(html).toContain('role="grid"');
    expect(html).toContain('role="columnheader"');
    expect(html).toContain('role="rowheader"');
    expect(html).toContain('role="gridcell"');
  });

  test("offers exactly one tab stop into the whole grid", () => {
    const html = render(partitions(2048));
    expect([...html.matchAll(/tabindex="0"/g)]).toHaveLength(1);
    expect(html).toContain('data-roving="true" tabindex="0"');
  });

  test("publishes each focusable node's real coordinate for delegated focus", () => {
    const html = render(target);
    // Pointer-focus on Bucket 1 has to replace the roving model's previous
    // stop before ArrowDown is interpreted. These coordinates are the bridge
    // from the focused DOM node to that model position.
    expect(html).toContain('data-matrix-row="-1" data-matrix-column="1"');
    expect(html).toContain('data-matrix-row="0" data-matrix-column="1"');
    expect(html).toContain('data-matrix-row="1" data-matrix-column="-1"');
  });
});

describe("the Paimon matrix's colour", () => {
  test("an evenly spread account is the ramp's even stop in every cell", () => {
    const html = render(evenAccount());
    const even = fillAt(buildQuickLookLut(readQuickLookRamp()), QUICK_LOOK_EVEN_POSITION);
    const fills = [...html.matchAll(/background:(#[0-9a-f]{6});--quick-look-ink/g)]
      .map((match) => match[1]);
    expect(fills.length).toBe(4);
    expect(new Set(fills)).toEqual(new Set([even!.background]));
  });

  test("zero load is the empty surface and an absent crossing is never coloured", () => {
    const html = render(target);
    // A retained coordinate holding nothing, and a coordinate the revision
    // never retained, are two different facts and two different marks.
    expect(html).toContain('class="quick-look-cell is-empty is-drill"');
    expect(html).toContain('class="quick-look-cell is-absent"');
    // The shared sentence names both coordinates, where Paimon's own named the
    // bucket axis alone (Phase 13).
    expect(html).toContain('aria-label="region=west × Bucket 0: no retained crossing"');
    const absent = html.slice(html.indexOf("is-absent"));
    expect(absent.slice(0, absent.indexOf("</div>"))).not.toContain("background:");
  });

  test("the level count is a reading and never a heat choice", () => {
    const html = render(target);
    const metrics = html.slice(html.indexOf('aria-label="Colour by"'));
    const group = metrics.slice(0, metrics.indexOf("</div>"));
    expect([...group.matchAll(/<button/g)]).toHaveLength(3);
    expect(group).toContain("Bytes");
    expect(group).toContain("Data files");
    expect(group).not.toContain("Non-empty levels");
    // It is stated in words wherever an exact cell speaks instead: the shared
    // coordinate sentence, then this format's own two readings after the value.
    expect(html).toContain(
      'aria-label="Open region=east / optional_region=NULL × Bucket 0:'
        + ' 80.3 KiB, 2 files, 2 levels, deletion vector"',
    );
    expect(html).toContain('class="quick-look-cell__rest" aria-hidden="true">2 files · 2 levels<');
  });

  test("states its column margin as a list and no longer as a per-row column", () => {
    const html = render(target);
    expect(html).toContain('class="quick-look-columns"');
    expect(html).toContain("Column total");
    expect(html).not.toContain("quick-look-total");
  });

  test("a pointed column lights its own margin line and no other", () => {
    // Each line is a memoised component handed two booleans (Phase 13), so the
    // one thing a crossing may change in this list is which line is lit.
    const html = render(target, null, "column:bucket:0");
    const lit = [...html.matchAll(/class="quick-look-columns__line is-hover" data-node="([^"]+)"/g)];
    expect(lit.map((match) => match[1])).toEqual(["column:bucket:0"]);
    // The head above the grid is the same node, so both margins agree.
    expect(html).toContain('class="quick-look-head is-hover"');
  });
});

describe("the Paimon matrix's two states of detail", () => {
  /** The same account with its rows folded into one range, as the Route asks. */
  const foldedAccount = () => {
    const folded = structuredClone(target) as QuickLookAccount;
    folded.detail = "folded";
    folded.rows = [{
      ...folded.rows[0],
      key: "rows:0-1",
      label: "#0–#1",
      short: "#0–#1",
      identity: null,
      folded: 2,
    }];
    folded.cells = folded.cells
      .filter((cell) => cell.row === 0)
      .map(({ nestedCount, ...cell }) => ({ ...cell, identity: null }));
    return normalizeQuickLookAccount(folded);
  };

  test("the filter is offered in both states, because it names a subject", () => {
    // The filter narrows the SUBJECT and never the state of one (Phase 13, V1),
    // so it is offered in both: the narrowed subject has its own folded and
    // `all` pair, and a reader can therefore narrow an elided picture and then
    // ask that subject for all of it. While the filter was a client-side
    // reading it belonged to the un-elided picture alone, which left a table of
    // more than 2,048 partitions with no way to one partition at all.
    expect(render(foldedAccount())).toContain('class="paimon-picture-filter"');
    expect(render(target)).toContain('class="paimon-picture-filter"');
    // A host that offers none — a bucket's card — draws none.
    expect(render(target, null, null, null)).not.toContain('class="paimon-picture-filter"');
  });

  test("a folded head offers the whole layer rather than a page of its own", () => {
    const html = render(foldedAccount());
    expect(html).toContain("quick-look-rowhead is-range is-drill");
    expect(html).toContain("Stands for 2 Partitions · loads all of them and goes to the first");
    expect(html).toContain("Show all partitions and buckets");
  });
});

/**
 * A narrowed target, as the Paimon card draws it (ADR-0087, Phase 13, V3, V5
 * and V7): the whole revision's readings in the scope strip, one scale sentence
 * rather than two, the no-match state as a reading of the filter, and the
 * control always reachable.
 */
describe("the Paimon matrix narrowed to some partitions", () => {
  /**
   * Four synthetic partitions narrowed to the one whose values hold `r1`, as
   * the wire states it: the rows and cells the projection kept, the counts it
   * matched, and the WHOLE account's scale.
   */
  const narrowed = (matched: number): QuickLookAccount => {
    const whole = partitions(4);
    // Row 1 is the one whose partition values hold `r1`, so a narrowed account
    // of one row is that row, re-indexed to the top as the projection does.
    const rows = whole.rows.slice(1, 1 + matched);
    const cells = whole.cells
      .filter((cell) => cell.row >= 1 && cell.row < 1 + matched)
      .map((cell) => ({ ...cell, row: cell.row - 1 }));
    // Every head weighs the cells that survived, on both axes (the margins
    // rule, F1): the columns are all kept and re-summed, and a column no
    // surviving row crossed reads the empty sum.
    const margin = (of: readonly QuickLookCell[]): QuickLookLoad => of.reduce<QuickLookLoad>(
      (total, cell) => ({
        bytes: total.bytes + cell.load.bytes,
        records: total.records === null || cell.load.records === null
          ? null
          : total.records + cell.load.records,
        deleteRecords: total.deleteRecords === null || cell.load.deleteRecords === null
          ? null
          : total.deleteRecords + cell.load.deleteRecords,
        leaves: total.leaves + cell.load.leaves,
      }),
      { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 },
    );
    return normalizeQuickLookAccount({
      ...structuredClone(whole),
      subject: { kind: "target", rowFilter: "r1" },
      rows: structuredClone(rows).map((row, at) => ({
        ...row,
        load: margin(cells.filter((cell) => cell.row === at)),
      })),
      columns: structuredClone(whole.columns).map((column, at) => ({
        ...column,
        load: margin(cells.filter((cell) => cell.column === at)),
      })),
      cells: structuredClone(cells),
      rowFilter: { text: "r1", matched, of: whole.rows.length },
      scale: {
        load: whole.cells.reduce<QuickLookLoad>(
          (total, cell) => ({
            bytes: total.bytes + cell.load.bytes,
            records: total.records === null || cell.load.records === null
              ? null
              : total.records + cell.load.records,
            deleteRecords: total.deleteRecords === null || cell.load.deleteRecords === null
              ? null
              : total.deleteRecords + cell.load.deleteRecords,
            leaves: total.leaves + cell.load.leaves,
          }),
          { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 },
        ),
        crossings: whole.cells.length,
      },
      coverage: { kind: "complete", leaves: cells.reduce((n, cell) => n + cell.load.leaves, 0) },
    } as unknown);
  };

  /** The mock's own narrowed target, decoded exactly as a native payload is. */
  const fixture = (text: string): QuickLookAccount => normalizeQuickLookAccount(
    browserPaimonQuickLookAccount(mockPaimonOverview, {
      subject: { kind: "target", rowFilter: text },
      detail: "all",
    }),
  );

  test("re-sums every column over the rows that survived, and reads them against the table", () => {
    // The margins rule through the Browser fixture, which is the account the
    // Mock draws (F1): under "west" the only west coordinate is bucket 1, so
    // bucket 0's column reads the empty sum — the whole table's 80.3 KiB left
    // the column when its row did — and its ratio is `0.0×` against the table's
    // own even share. Under "east" the same column holds 80.3 KiB over one row
    // member, which is twice the table's share of 40.2 KiB per crossing.
    const line = (markup: string, node: string): string => {
      const at = markup.indexOf(`data-node="${node}"`);
      const from = markup.lastIndexOf("<button", at);
      return markup.slice(from, markup.indexOf("</button>", at));
    };

    const west = fixture("west");
    expect(west.rowFilter).toEqual({ text: "west", matched: 1, of: 2 });
    const westLine = line(render(west, null, null, "west"), "column:bucket:0");
    expect(westLine).toContain(">0 B<");
    expect(westLine).toContain(">0.0×<");
    // The footer names the narrowed subject, and the scope strip keeps the
    // revision's own readings.
    expect(render(west, null, null, "west"))
      .toContain("1 of 2 partitions matching “west”");

    const east = fixture("east");
    const eastLine = line(render(east, null, null, "east"), "column:bucket:0");
    expect(eastLine).toContain(">80.3 KiB<");
    expect(eastLine).toContain(">2.0×<");
    // Unfiltered, the same column is one column total of the whole table and
    // sits at its even share.
    const whole = normalizeQuickLookAccount(target);
    expect(line(render(whole), "column:bucket:0")).toContain(">1.0×<");
  });

  test("keeps the revision's own totals in the scope strip while the list shortens", () => {
    // Active files and Stored bytes are facts of the bound Snapshot (ADR-0129),
    // so they are the scale the account published and never the margin of the
    // rows that matched.
    const account = narrowed(1);
    const html = render(account);
    const scope = html.slice(
      html.indexOf('class="paimon-picture-revision-scope__facts"'),
      html.indexOf('class="paimon-picture-revision-body"'),
    );
    expect(scope).toContain(`<dd>${account.scale!.load.leaves}</dd>`);
    expect(account.scale!.load.leaves)
      .toBeGreaterThan(account.cells.reduce((n, cell) => n + cell.load.leaves, 0));
    // The one scale is stated once: the shared guide says it against the whole
    // target, so Paimon's own sentence about it stands down.
    const info = paimonPictureInfo(account, "bytes", "4x", translate, createFormatters("en"));
    expect(info.join(" ")).toContain("Colour is read against the whole target");
    expect(info.join(" ")).not.toContain("One scale spans this whole account");
    expect(
      paimonPictureInfo(
        normalizeQuickLookAccount(target), "bytes", "4x", translate, createFormatters("en"),
      ).join(" "),
    ).toContain("One scale spans this whole account");
  });

  test("says nothing matched inside the picture, which never remounts the input", () => {
    // A narrowed account with no rows still draws the picture (Phase 13, F2):
    // the controls row with the input in its usual place, the head row with the
    // columns the filter keeps, the sentence where the rows would be, and the
    // column totals. The DOM shape is the matching render's, so the input is
    // one element across the match / no-match / cleared transitions rather than
    // a control that remounts under the reader's caret.
    const html = render(narrowed(0), null, null, "r1");
    const matching = render(narrowed(1), null, null, "r1");

    expect(html).toContain("No partitions match this filter.");
    expect(html).not.toContain("No active data files in this subject.");
    // One grid, its column heads, and a head row alone.
    expect([...html.matchAll(/role="grid"/g)]).toHaveLength(1);
    expect(html).toContain('aria-rowcount="1"');
    expect(html).toContain('aria-label="Expand Bucket 0"');
    expect(html).toContain('<p class="quick-look-no-rows" role="status">');
    // Inside the scroll box, where the rows would be — after the head row and
    // before the box closes.
    const scroll = html.indexOf('class="quick-look-scroll"');
    expect(html.indexOf('class="quick-look-no-rows"')).toBeGreaterThan(scroll);
    expect(html.indexOf('class="quick-look-no-rows"'))
      .toBeLessThan(html.indexOf('class="quick-look-columns"'));
    // The column totals are drawn and read zero after F1.
    expect(html).toContain('class="quick-look-columns__line"');
    expect(html).toContain("0 of 4 partitions matching “r1”");
    // And the input's markup is the matching render's, apart from its value.
    const input = (markup: string) => /<input [^>]*class="paimon-picture-filter"[^>]*\/>/
      .exec(markup)?.[0] ?? "";
    expect(input(html)).not.toBe("");
    expect(input(html)).toBe(input(matching));
    expect(html).toContain('value="r1"');

    // An UNFILTERED revision with nothing in it has nothing to cross at all and
    // keeps the card's own sentence beside its lineage.
    const empty = structuredClone(target) as QuickLookAccount;
    empty.rows = [];
    empty.cells = [];
    empty.columns = empty.columns.map((column) => ({
      ...column,
      load: { bytes: 0, records: 0, deleteRecords: 0, leaves: 0 },
    }));
    empty.coverage = { kind: "complete", leaves: 0 };
    const emptyHtml = render(normalizeQuickLookAccount(empty));
    expect(emptyHtml).toContain("No active data files in this subject.");
    expect(emptyHtml).not.toContain("No partitions match this filter.");
    expect(emptyHtml).toContain("Why does this subject have no picture?");
    expect(emptyHtml).not.toContain('role="grid"');
  });

  test("draws the lineage and no totals for a layout the Open budget cut", () => {
    // The layout section was cut at Open, so the account states the axis, the
    // attempt and the bound and draws nothing — but it kept its ribbon, and a
    // scope strip that printed the margin of no rows would state a confident
    // zero for a revision it could not read (Phase 13, V7).
    const refused = structuredClone(target) as QuickLookAccount;
    refused.rows = [];
    refused.cells = [];
    refused.columns = [];
    refused.coverage = {
      kind: "notRetained",
      axis: "partition identities",
      attempted: 30_000,
      limit: 20_000,
    };
    const html = render(normalizeQuickLookAccount(refused));
    expect(html).toContain("not retained · partition identities stopped at 20,000 of 30,000");
    expect(html).toContain('class="paimon-picture-revision-map"');
    expect(html).toContain('aria-label="Metadata lineage"');
    expect(html).not.toContain('class="paimon-picture-revision-scope__facts"');
    expect(html).not.toContain('role="grid"');
    expect(html).toContain("Why does this subject have no picture?");
  });
});

describe("what the Paimon card says about itself", () => {
  test("moves the scale sentence behind the header's ⓘ", () => {
    const html = render(target);
    expect(html).toContain('class="quick-look-info__trigger"');
    expect(html).toContain('aria-label="About this picture"');
    // The sentence is the popover's now; the flow keeps only what changes.
    expect(html).not.toContain("One scale spans this whole account");
  });

  test("a bucket claims pending only for its own file window", () => {
    const other: PaimonAccountPageRequest = {
      kind: "dataFileIdentities",
      parent: {
        kind: "bucketCoordinate",
        bucketCoordinateReference: "paimon-bucket-somebody-else",
      } as PaimonAccountPageRequest["parent"],
      offset: 0,
      limit: 100,
    };
    // The Current Revision slot is one per Session and every collection on the
    // page moves it, so another page's read is not this picture's coverage.
    const foreign = render(bucket, other);
    expect(foreign).toContain("This bucket’s file window is not loaded");
    expect(foreign).not.toContain("account-chip--coverage is-pending");
    const mine = render(bucket, {
      ...other,
      parent: {
        kind: "bucketCoordinate",
        bucketCoordinateReference: coordinate.bucketCoordinateReference,
      },
    });
    expect(mine).toContain("account-chip--coverage is-pending");
  });
});

describe("the shared Snapshot scope for metadata and distribution", () => {
  test("the metadata tree precedes its peer distribution inside one revision map", () => {
    const html = render(normalizeQuickLookAccount(target));
    const controls = html.indexOf('class="quick-look-controls"');
    const root = html.indexOf('class="paimon-picture-revision-scope"');
    const metadata = html.indexOf('class="paimon-picture-revision-metadata"');
    const distribution = html.indexOf('class="paimon-picture-revision-distribution"');
    const grid = html.indexOf('role="grid"');
    expect(controls).toBeGreaterThan(-1);
    expect(root).toBeGreaterThan(-1);
    expect(metadata).toBeGreaterThan(root);
    expect(distribution).toBeGreaterThan(metadata);
    expect(controls).toBeGreaterThan(distribution);
    expect(grid).toBeGreaterThan(controls);
    // The ribbon keeps its own accessible name; what is gone is the lineage's
    // disclosure. The one disclosure left is the shared table twin, which the
    // Paimon layout draws like every other format's card (ADR-0131).
    expect(html.match(/<details/g)?.length ?? 0).toBe(1);
    expect(html).toContain('class="quick-look-twin"');
    expect(html.indexOf('class="quick-look-twin"')).toBeGreaterThan(html.indexOf("quick-look-columns"));
  });

  test("the snapshot is the root and every other head is one branch with its own artifacts", () => {
    const account = normalizeQuickLookAccount(target);
    const ribbon = account.ribbon!;
    expect(ribbon[0].kind).toBe("snapshot");
    const html = render(account);
    const tree = html.slice(html.indexOf('class="paimon-picture-revision-map"'), html.indexOf('class="quick-look-scroll"'));
    // The root stands alone before the branch list; one <li> per remaining head, in ribbon order.
    const root = tree.indexOf('class="paimon-picture-revision-scope"');
    const list = tree.indexOf('class="paimon-picture-lineage__branches"');
    expect(root).toBeGreaterThan(-1);
    expect(list).toBeGreaterThan(root);
    expect(tree.slice(root, list)).toContain(`data-node="ribbon:${ribbon[0].key}"`);
    const branches = tree.match(/<li class="paimon-picture-lineage__branch"/g) ?? [];
    expect(branches).toHaveLength(ribbon.length - 1);
    const order = ribbon.slice(1).map((head) => tree.indexOf(`data-node="ribbon:${head.key}"`));
    expect(order.every((index) => index > list)).toBe(true);
    expect([...order].sort((left, right) => left - right)).toEqual(order);
    // A head's members follow it after an arrow, inside its own branch; a memberless head has neither.
    for (const head of ribbon.slice(1)) {
      const at = tree.indexOf(`data-node="ribbon:${head.key}"`);
      const next = tree.indexOf('<li class="paimon-picture-lineage__branch"', at);
      const branch = tree.slice(at, next === -1 ? undefined : next);
      expect(branch.includes("quick-look-ribbon__arrow")).toBe(head.members.length > 0);
      for (const member of head.members) {
        expect(branch).toContain(`data-node="ribbon:${head.key}/${member.key}"`);
      }
    }
  });

  test("keeps a rootless ribbon and the full distribution without inventing a Snapshot", () => {
    const rootless = structuredClone(target);
    rootless.ribbon = rootless.ribbon!.slice(1);
    const html = render(rootless);
    expect(html).not.toContain('class="paimon-picture-revision-scope"');
    expect(html).toContain('aria-label="Metadata lineage"');
    expect(html).toContain('role="grid"');
  });

  test("traces only a metadata member's declaring branch back to the shared Snapshot", () => {
    const head = target.ribbon!.find((head) => head.kind === "manifestList")!;
    const key = `ribbon:${head.key}/${head.members[0].key}`;
    const html = render(target, null, key);
    expect(html).toContain('class="paimon-picture-revision-scope is-related"');
    expect([...html.matchAll(/class="paimon-picture-lineage__branch is-related"/g)]).toHaveLength(1);
    const selected = html.slice(html.indexOf('class="paimon-picture-lineage__branch is-related"'));
    expect(selected.slice(0, selected.indexOf('</li>'))).toContain(`data-node="${key}"`);
    // Each chip is handed only the part of the active key that names it
    // (Phase 13), so exactly one chip in the whole lineage lights.
    const lit = [...html.matchAll(/class="quick-look-chip[^"]*is-hover[^"]*" data-node="([^"]+)"/g)];
    expect(lit.map((match) => match[1])).toEqual([key]);
    // Both data and metadata keep the same complete revision totals.
    expect(html).toContain('class="paimon-picture-revision-scope__facts"');
    expect(html).toContain('role="grid"');
  });

  test("a bucket picture, which carries no lineage, draws no ribbon", () => {
    expect(render(normalizeQuickLookAccount(bucket))).not.toContain('class="quick-look-ribbon');
  });
});
