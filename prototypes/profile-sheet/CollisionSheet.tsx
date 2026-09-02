import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";
import { coverage, difference, inkCount, rasteriseProbe, readyForProbes, selfTest, MAGNIFIED, type Coverage, type SelfTest } from "./raster";

// The pairs no Render Profile can rescue.
//
// ADR-0090 settled how many drawings each namespace needs. It could not settle
// these: a pair already indistinguishable at 32px does not become distinguishable
// by being redrawn at 12px too. They are a drawing problem, and the ADR says so
// and leaves them.
//
// This sheet is for working through them, and its argument is that the count is
// the least interesting fact about them. What matters is the kinship of the two
// marks:
//
//   siblings  — same format, same Semantic Role. Looking alike is the design
//               working. A Data Page V1 and a V2 *should* read as two of a kind;
//               the question is only whether the thing that separates them
//               survives. A shared silhouette here is a feature with a bug in it.
//   cousins   — same format, different role. The format is one story, so shared
//               construction is defensible, but the roles are supposed to be
//               legible apart. Worth a differentiator.
//   strangers — different formats entirely. Two unrelated concepts that happen to
//               have been drawn the same. Nothing justifies this; it is the only
//               class that is a plain defect.
//
// Sorting by percentage puts the siblings on top, because siblings are the pairs
// most likely to be close. Sorting by kinship puts the actual defects on top.

type Node = (typeof ALL_CURRENT_NODES)[number];
type Kin = "strangers" | "cousins" | "siblings";

/**
 * Every node that draws a given silhouette.
 *
 * A silhouette used to belong to exactly one node. Now that Iceberg, Delta and
 * Hudi reuse a mark wherever they reuse a concept, one drawing can serve several
 * formats, and picking the first node that happens to hold the id gets the
 * kinship wrong: `data-file` is drawn by Paimon, Iceberg, Delta and Hudi, so a
 * collision against it was being reported as a stranger to Paimon when it was
 * also a same-tree neighbour of Delta's.
 */
function usersOf(nodes: Node[], glyphId: string): Node[] {
  return nodes.filter((n) => n.glyphId === glyphId);
}

/** Under this share of differing ink two marks read as one at a glance. */
const MERGED_AT = 0.25;

const KIN_COPY: Record<Kin, { label: string; verdict: string }> = {
  strangers: {
    label: "Strangers",
    verdict:
      "Different formats. Nothing in the vocabulary makes these two related, so a shared silhouette is a straight defect — redraw one.",
  },
  cousins: {
    label: "Cousins",
    verdict:
      "Same format, different Semantic Role. Shared construction is defensible; reading as the same role is not. Needs a differentiator, not a new drawing.",
  },
  siblings: {
    label: "Siblings",
    verdict:
      "Same format, same Semantic Role. These are meant to read as two of a kind — the family is working. The question is only whether what separates them survives at size.",
  },
};

/**
 * The closest relationship any pair of users of the two silhouettes has.
 *
 * Closest, not first: two marks are as related as the most related pair of
 * nodes that draw them, because that is the pair a reader can see side by side.
 * Strangers is the only verdict that requires no format in common at all.
 */
function kinship(as: Node[], bs: Node[]): Kin {
  let kin: Kin = "strangers";
  for (const a of as) {
    for (const b of bs) {
      if (a.format !== b.format) continue;
      if (a.role === b.role) return "siblings";
      kin = "cousins";
    }
  }
  return kin;
}

type Collision = {
  a: Node;
  b: Node;
  aUsers: Node[];
  bUsers: Node[];
  kin: Kin;
  at32: number;
  at12: number;
  cov32: Coverage[];
};

const KIN_ORDER: Kin[] = ["strangers", "cousins", "siblings"];

/**
 * Paint which mark covers which pixel: the map behind the percentage.
 *
 * The number says how far apart two marks are. It cannot say *where*, and where
 * is the whole of the redrawing question — a pair differing by one detail in the
 * corner and a pair differing by a scattering of antialiasing all over score
 * about the same and need completely different fixes.
 */
function CoverageMap({ cov }: { cov: Coverage[] }): ReactNode {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const img = ctx.createImageData(MAGNIFIED, MAGNIFIED);
    const paint = { shared: [122, 128, 136, 150], onlyA: [255, 176, 66, 255], onlyB: [88, 190, 255, 255], empty: [0, 0, 0, 0] } as const;
    for (let i = 0; i < cov.length; i += 1) {
      const [r, g, b, a] = paint[cov[i]];
      img.data[i * 4] = r;
      img.data[i * 4 + 1] = g;
      img.data[i * 4 + 2] = b;
      img.data[i * 4 + 3] = a;
    }
    ctx.putImageData(img, 0, 0);
  }, [cov]);
  return <canvas className="cs-map" ref={ref} width={MAGNIFIED} height={MAGNIFIED} />;
}

export function CollisionSheet(): ReactNode {
  const hostRef = useRef<HTMLDivElement>(null);
  const [rows, setRows] = useState<Collision[] | null>(null);
  const [check, setCheck] = useState<SelfTest | null>(null);
  // How many silhouettes the instrument actually reached, which is the only
  // honest denominator — the first audit divided by the full vocabulary while
  // measuring two thirds of it.
  const [measured, setMeasured] = useState(0);
  const [blank, setBlank] = useState<string[]>([]);

  // One entry per distinct silhouette: several nodes share a drawing.
  const glyphs = useMemo(() => {
    const seen = new Map<string, Node>();
    for (const node of ALL_CURRENT_NODES) {
      if (!seen.has(node.glyphId)) seen.set(node.glyphId, node);
    }
    return [...seen.values()];
  }, []);

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      const host = hostRef.current;
      if (!host) return;
      await readyForProbes();
      const probe = (size: number, id: string) =>
        host.querySelector(`[data-probe="${size}"][data-glyph="${id}"]`);

      // Nothing below is worth reading until the instrument proves it can see a
      // size difference at all, and that its threshold is not eating the detail.
      const all12 = glyphs.map((g) => probe(12, g.glyphId)).filter((n): n is Element => n !== null);
      const all32 = glyphs.map((g) => probe(32, g.glyphId)).filter((n): n is Element => n !== null);
      const verdict = await selfTest(all12, all32);
      if (cancelled) return;
      setCheck(verdict);
      if (!verdict.ok) return;

      const big: Record<string, Uint8ClampedArray> = {};
      const tiny: Record<string, Uint8ClampedArray> = {};
      const blanks: string[] = [];
      for (const g of glyphs) {
        const b = probe(32, g.glyphId);
        const s = probe(12, g.glyphId);
        if (!b || !s) continue;
        const [pb, ps] = await Promise.all([rasteriseProbe(b, 32), rasteriseProbe(s, 12)]);
        // A probe that drew nothing scores 100% different from everything and so
        // disappears from both lists looking like a clean result. Count them.
        if (pb && inkCount(pb) > 0) big[g.glyphId] = pb;
        else blanks.push(g.glyphId);
        if (ps && inkCount(ps) > 0) tiny[g.glyphId] = ps;
      }

      const found: Collision[] = [];
      const ids = Object.keys(big).filter((id) => id in tiny);
      if (!cancelled) {
        setMeasured(ids.length);
        setBlank(blanks);
      }
      const node = (id: string) => glyphs.find((g) => g.glyphId === id)!;
      const all = [...ALL_CURRENT_NODES];
      for (let i = 0; i < ids.length; i += 1) {
        for (let j = i + 1; j < ids.length; j += 1) {
          const at32 = difference(big[ids[i]], big[ids[j]]);
          if (at32 >= MERGED_AT) continue;
          const aUsers = usersOf(all, ids[i]);
          const bUsers = usersOf(all, ids[j]);
          found.push({
            a: node(ids[i]),
            b: node(ids[j]),
            aUsers,
            bUsers,
            kin: kinship(aUsers, bUsers),
            at32,
            at12: difference(tiny[ids[i]], tiny[ids[j]]),
            cov32: coverage(big[ids[i]], big[ids[j]]),
          });
        }
      }
      // Defects first, then worst-first inside each class.
      found.sort((x, y) => KIN_ORDER.indexOf(x.kin) - KIN_ORDER.indexOf(y.kin) || x.at32 - y.at32);
      if (!cancelled) setRows(found);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [glyphs]);

  const counts = useMemo(() => {
    const c: Record<Kin, number> = { strangers: 0, cousins: 0, siblings: 0 };
    for (const r of rows ?? []) c[r.kin] += 1;
    return c;
  }, [rows]);

  return (
    <div className="cs" ref={hostRef}>
      {/* Off-screen probes: one rendering of every silhouette at each size. */}
      <div className="ca-probes" aria-hidden="true">
        {glyphs.map((g) => (
          <span key={`b-${g.glyphId}`} data-probe="32" data-glyph={g.glyphId}>
            <StructureGlyph node={g} size={32} monochrome />
          </span>
        ))}
        {glyphs.map((g) => (
          <span key={`s-${g.glyphId}`} data-probe="12" data-glyph={g.glyphId}>
            <StructureGlyph node={g} size={12} monochrome />
          </span>
        ))}
      </div>

      <p className={`cs-check${(check && !check.ok) || blank.length > 0 ? " is-bad" : ""}`}>
        {check === null ? "checking the instrument…" : `${check.ok ? "Instrument checks out" : "INSTRUMENT BROKEN"} — ${check.note}`}
        {blank.length > 0 && ` · ${blank.length} probe(s) drew no ink and are missing from the comparison: ${blank.join(", ")}`}
      </p>

      {rows !== null && (
        <p className="cs-tally">
          {rows.length === 0 ? "No pairs sit" : rows.length === 1 ? "One pair sits" : `${rows.length} pairs sit`} under{" "}
          {MERGED_AT * 100}% apart at 32px, of {(measured * (measured - 1)) / 2} compared across {measured} of {glyphs.length}{" "}
          silhouettes.{" "}
          {rows.length === 0
            ? "Every silhouette is distinct at presentation size."
            : `All of them are listed — ${counts.strangers} strangers, ${counts.cousins} cousins, ${counts.siblings} siblings. Strangers are the only class that is a defect on its face.`}
        </p>
      )}

      {KIN_ORDER.map((kin) => {
        const group = (rows ?? []).filter((r) => r.kin === kin);
        if (rows === null || group.length === 0) return null;
        return (
          <section className="cs-group" key={kin}>
            <header>
              <h3>
                <span className={`cs-kin is-${kin}`}>{KIN_COPY[kin].label}</span>
                {group.length} {group.length === 1 ? "pair" : "pairs"}
              </h3>
              <p>{KIN_COPY[kin].verdict}</p>
            </header>
            {group.map((r) => (
              <article className="cs-pair" key={`${r.a.glyphId}|${r.b.glyphId}`}>
                <div className="cs-specimens">
                  <span className="cs-col">
                    <StructureGlyph node={r.a} size={32} monochrome />
                    <StructureGlyph node={r.a} size={12} monochrome />
                    <i className="cs-swatch is-a" />
                  </span>
                  <span className="cs-col">
                    <StructureGlyph node={r.b} size={32} monochrome />
                    <StructureGlyph node={r.b} size={12} monochrome />
                    <i className="cs-swatch is-b" />
                  </span>
                  <CoverageMap cov={r.cov32} />
                </div>
                <div className="cs-body">
                  <code>{r.a.nativeKind}</code>
                  <code>{r.b.nativeKind}</code>
                  <p className="cs-meta">
                    {[...new Set([...r.aUsers, ...r.bUsers].map((n) => n.format))].join(" · ")} —{" "}
                    {[...new Set([...r.aUsers, ...r.bUsers].map((n) => n.role))].join(" · ")}
                    {(r.aUsers.length > 1 || r.bUsers.length > 1) &&
                      ` · drawn by ${r.aUsers.length} and ${r.bUsers.length} nodes`}
                  </p>
                </div>
                <div className="cs-nums">
                  <b className="is-bad">{(r.at32 * 100).toFixed(0)}%</b>
                  <span>apart at 32</span>
                  <b>{(r.at12 * 100).toFixed(0)}%</b>
                  <span>at 12</span>
                </div>
              </article>
            ))}
          </section>
        );
      })}
    </div>
  );
}
