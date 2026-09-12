import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { browserPaimonQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import { PaimonQuickLookCard } from "../src/components/paimon/PaimonQuickLookCard";
import {
  PAIMON_MATRIX_OVERSCAN,
  PAIMON_MATRIX_ROW,
  PAIMON_MATRIX_VISIBLE,
} from "../src/components/paimon/paimonMatrixModel";
import {
  buildQuickLookLut,
  fillAt,
  QUICK_LOOK_EVEN_POSITION,
  quickLookColumnTracks,
  readQuickLookRamp,
} from "../src/components/quicklook/quickLookModel";
import { I18nProvider } from "../src/i18n";
import { mockPaimonOverview } from "../src/mockData";
import { stylesheet as styles } from "./stylesheet";
import type {
  PaimonAccountPageRequest,
  QuickLookAccount,
  QuickLookRequest,
} from "../src/types";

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
        hoverKey={null}
        onHover={() => undefined}
        onDrill={() => undefined}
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
  test("draws one window of a 2,048-row account and states the rest as spacers", () => {
    const html = render(partitions(2048));
    const drawn = [...html.matchAll(/class="paimon-matrix-line"/g)].length;
    // The window plus its overscan, and never the account: 2,048 rows of two
    // cells each is 4,096 elements the reader is not looking at.
    expect(drawn).toBe(PAIMON_MATRIX_VISIBLE + PAIMON_MATRIX_OVERSCAN * 2);
    const spacers = [...html.matchAll(/class="paimon-matrix-spacer"[^>]*height:(\d+)px/g)];
    expect(spacers.length).toBeLessThanOrEqual(2);
    // Every row the window does not draw is still counted, so the scroll box
    // measures the account rather than the part of it on screen.
    expect(Number(spacers.at(-1)![1])).toBe((2048 - drawn) * PAIMON_MATRIX_ROW);
    // ...and the reader is told how many there are, not how many are drawn.
    expect(html).toContain('aria-rowcount="2049"');
    // One row pitch, published to the sheet out of the constant the window
    // above was measured with — never a second literal in the CSS.
    expect(html).toContain(`--paimon-matrix-row:${PAIMON_MATRIX_ROW}px`);
  });

  test("prints the second in-cell line only where a track can carry one", () => {
    // The three readings are in the label at every width; the second line is
    // the wide density's, and the two halves of that rule live in two files.
    expect(render(target)).toContain('class="paimon-matrix-cell__rest"');
    expect(styles).toMatch(/\.paimon-matrix-cell__rest \{ display: none;/);
    expect(styles).toContain(
      '.paimon-matrix[data-density="wide"] .paimon-matrix-cell__rest { display: block; }',
    );
  });

  test("sizes its columns with the shared picture's own tracks", () => {
    const html = render(target);
    expect(html).toContain(
      `grid-template-columns:${quickLookColumnTracks(target.columns, new Set())}`,
    );
    // Horizontal, uniform and ellipsized, with the whole name in `title` — the
    // rule the owner stated twice (ADR-0087, Phases 10 and 11).
    expect(html).toContain('aria-label="Bucket 0" title="Bucket 0"');
    expect(html).toContain('<span class="paimon-matrix-head__label">0</span>');
    expect(html).not.toContain("vertical-rl");
  });

  test("keeps the head row and the partition column addressable while it scrolls", () => {
    const html = render(target);
    // The one geometry ADR-0128's styling exception bought, asserted where it
    // is declared rather than in a screenshot.
    expect(html).toContain('class="paimon-matrix-head"');
    expect(html).toContain('class="paimon-matrix-rowhead is-drill"');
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
    expect(html).toContain('class="paimon-matrix-cell is-empty is-drill"');
    expect(html).toContain('class="paimon-matrix-cell is-absent"');
    expect(html).toContain('aria-label="No retained bucket coordinate"');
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
    // It is stated in words wherever an exact cell speaks instead.
    expect(html).toContain("Bucket 0: 80.3 KiB, 2 files, 2 levels");
  });

  test("states its column margin as a list and no longer as a per-row column", () => {
    const html = render(target);
    expect(html).toContain('class="quick-look-columns"');
    expect(html).toContain("Column total");
    expect(html).not.toContain("paimon-matrix-total");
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

  test("the filter belongs to the un-elided picture alone", () => {
    // Exactly two states and never a third: a folded picture that could also be
    // filtered would be elided AND partial, which is the mix ADR-0087 forbids.
    expect(render(foldedAccount())).not.toContain('class="paimon-picture-filter"');
    expect(render(target)).toContain('class="paimon-picture-filter"');
  });

  test("a folded head offers the whole layer rather than a page of its own", () => {
    const html = render(foldedAccount());
    expect(html).toContain("paimon-matrix-rowhead is-range is-drill");
    expect(html).toContain("Stands for 2 Partitions · loads all of them and goes to the first");
    expect(html).toContain("Show all partitions and buckets");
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

describe("the lineage before the matrix, as a tree (owner, 2026-09-12)", () => {
  test("the target's lineage is drawn between the controls and the grid, not behind a disclosure", () => {
    const html = render(normalizeQuickLookAccount(target));
    const controls = html.indexOf('class="paimon-picture-controls"');
    const ribbon = html.indexOf('class="quick-look-ribbon paimon-picture-lineage"');
    const grid = html.indexOf('role="grid"');
    expect(controls).toBeGreaterThan(-1);
    expect(ribbon).toBeGreaterThan(controls);
    expect(grid).toBeGreaterThan(ribbon);
    // The ribbon keeps its own accessible name; what is gone is the disclosure.
    expect(html).not.toContain("<details");
    expect(html).not.toContain("<summary");
  });

  test("the snapshot is the root and every other head is one branch with its own artifacts", () => {
    const account = normalizeQuickLookAccount(target);
    const ribbon = account.ribbon!;
    expect(ribbon[0].kind).toBe("snapshot");
    const html = render(account);
    const tree = html.slice(html.indexOf('class="quick-look-ribbon paimon-picture-lineage"'), html.indexOf('class="paimon-matrix-scroll"'));
    // The root stands alone before the branch list; one <li> per remaining head, in ribbon order.
    const root = tree.indexOf('class="paimon-picture-lineage__root"');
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

  test("aligns every lineage branch on one shared head-to-member grid", () => {
    const tree = styles.match(/\.paimon-picture-lineage \{([^}]*)\}/)?.[1] ?? "";
    const branches = styles.match(/\.paimon-picture-lineage__branches \{([^}]*)\}/)?.[1] ?? "";
    const branch = styles.match(/\.paimon-picture-lineage__branch \{([^}]*)\}/)?.[1] ?? "";

    // The Snapshot owns one root rail and every child enters the same branch
    // rail. A content-width auto-fit row scatters siblings across unrelated x
    // positions and makes four independent chains look like one tree.
    expect(tree).toContain("grid-template-columns: max-content 18px minmax(0,1fr)");
    expect(branches).toContain("grid-column: 3");
    expect(branches).not.toContain("auto-fit");
    // Every branch reserves the same head, arrow and member tracks, so a long
    // manifest name cannot shift the artifact column for only that row.
    expect(branch).toContain("display: grid");
    expect(branch).toContain(
      "grid-template-columns: minmax(0,220px) 12px minmax(0,1fr)",
    );
    // Build the trunk out of each live branch row. Fixed top/bottom offsets on
    // the whole list leave a dangling stem when the first or last row wraps.
    expect(styles).toContain(".paimon-picture-lineage__branch::after {");
    expect(styles).toContain(
      ".paimon-picture-lineage__branch:first-child::after { top: 50%; }",
    );
    expect(styles).toContain(
      ".paimon-picture-lineage__branch:last-child::after { bottom: 50%; }",
    );
    expect(styles).not.toContain(".paimon-picture-lineage__branches::before");
  });

  test("a bucket picture, which carries no lineage, draws no ribbon", () => {
    expect(render(normalizeQuickLookAccount(bucket))).not.toContain('class="quick-look-ribbon');
  });
});
