import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { PrototypeBaseline } from "../harness/PrototypeHarness";
import { ALL_CURRENT_NODES, StructureGlyph } from "../data-format-icons/DataFormatIconsPrototype";
import { coverage, difference, inkCount, rasteriseProbe, readyForProbes, selfTest, toneDifference, MAGNIFIED, type Coverage, type SelfTest } from "../profile-sheet/raster";
import { CANDIDATES, CURRENT, PAGE_FRAME, type Candidate } from "./candidates";

// Choosing a redraw for the one pair no Render Profile can rescue.
//
// Three numbers decide a candidate, and a candidate that wins one by losing
// another has not won:
//
//   pair       — how far V1 sits from V2, at each profile size. The failing axis.
//   family     — the worst pair among the five Page kinds THAT INVOLVES V1 or V2.
//                A candidate can separate V1 from V2 by walking into the Index
//                Page, and the pair number alone would call that a success.
//
//                Restricting it to pairs the candidate touches is not a
//                convenience. The worst pair in the family overall is Dictionary
//                against Unknown at 24%, which no candidate here causes and none
//                can fix; scoring it against every candidate put the whole scale
//                under the floor and made "fails" look like a fact about the
//                candidates when it was a fact about their neighbours. It is
//                reported separately, as the standing condition it is.
//   foreign    — the nearest of the other 38 silhouettes in the system. Same
//                trap, one namespace wider.
//
// Everything is rasterised at the size it is really drawn and inked at half
// coverage, through the same module the profile sheet uses, so the numbers here
// and there mean the same thing. The self-test is printed before any of them.

const SIZES = [12, 16, 24, 32] as const;
type Size = (typeof SIZES)[number];

/** Under this share of differing ink two marks read as one to a scanning reader. */
const FLOOR = 0.25;

/** The three Page kinds a candidate is not allowed to become. */
const SIBLINGS: { id: string; name: string; markup: string }[] = [
  {
    id: "dictionary",
    name: "Dictionary Page",
    markup: `${PAGE_FRAME}<path d="M4.6 4.6h2.4v2.2H4.6zM4.6 7.9h2.4v2.2H4.6zM4.6 11.2h2.4v1.6H4.6z" fill="currentColor" stroke="none" /><path d="M8.4 5.7h3.2M8.4 9h3.2M8.4 12h3.2" />`,
  },
  {
    id: "index",
    name: "Index Page",
    markup: `${PAGE_FRAME}<path d="M5 8.4h6M5 11.4h6" /><path d="M4.3 2.9h3.4v4.2l-1.7-1.3-1.7 1.3z" fill="currentColor" stroke="none" />`,
  },
  {
    id: "unknown",
    name: "Unknown Page",
    markup: `${PAGE_FRAME}<path d="M8 4.1a2.35 2.35 0 0 1 1.3 4.3c-.5.35-.62.6-.62 1.1h-1.36c0-.98.28-1.42.95-1.88a1 1 0 1 0-1.52-.86H5.4A2.6 2.6 0 0 1 8 4.1z" fill="currentColor" stroke="none" /><circle cx="8" cy="11" r=".72" fill="currentColor" stroke="none" />`,
  },
];

/**
 * Page kinds, which the family check already owns.
 *
 * The two a candidate replaces plus the three it lives beside. Leaving the
 * siblings in the foreign set would double-count them and, worse, label a
 * family collision as a foreign one, which points at the wrong repair.
 */
const REPLACED = new Set([
  "local:data-page-v1",
  "local:data-page-v2",
  "local:dictionary-page",
  "local:page-index",
  "local:unknown-page",
]);

function Mark({ markup, size }: { markup: string; size: number }): ReactNode {
  return (
    <svg
      className="pc-mark"
      style={{ width: size, height: size }}
      viewBox="0 0 16 16"
      aria-hidden="true"
      focusable="false"
    >
      <g
        fill="none"
        stroke="currentColor"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeWidth="1.25"
        dangerouslySetInnerHTML={{ __html: markup }}
      />
    </svg>
  );
}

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
  return <canvas className="pc-map" ref={ref} width={MAGNIFIED} height={MAGNIFIED} />;
}

type Score = {
  pair: Record<Size, number>;
  tone: Record<Size, number>;
  familyWorst: { at12: number; a: string; b: string };
  familyStanding: { at12: number; a: string; b: string };
  foreignWorst: { at12: number; name: string; member: string };
  inkV1: number;
  inkV2: number;
  cov12: Coverage[];
  cov32: Coverage[];
};

/**
 * The honest separation at a size: the lower of the silhouette and tone measures.
 *
 * A candidate does not get to claim distance that only one of the two grants it.
 * Where they agree, either will do; where they diverge, the divergence is the
 * finding, and it always runs the same way -- a mark leaning on sub-threshold
 * tone scores high on the silhouette and low on tone.
 */
function honest(s: Score, size: Size): number {
  return Math.min(s.pair[size], s.tone[size]);
}

/** Beyond this gap, a candidate is leaning on ink the silhouette cannot see. */
const TONE_GAP = 0.1;

function verdictOf(s: Score): "clears" | "marginal" | "fails" {
  const h = honest(s, 12);
  if (h < FLOOR || s.familyWorst.at12 < FLOOR || s.foreignWorst.at12 < FLOOR) return "fails";
  if (h < FLOOR + 0.08) return "marginal";
  return "clears";
}

function Chooser(): ReactNode {
  const hostRef = useRef<HTMLDivElement>(null);
  const [scores, setScores] = useState<Record<string, Score> | null>(null);
  const [check, setCheck] = useState<SelfTest | null>(null);
  const [blind, setBlind] = useState(false);

  const all = useMemo(() => [CURRENT, ...CANDIDATES], []);

  // One node per distinct foreign silhouette, for the collision check.
  const foreign = useMemo(() => {
    const seen = new Map<string, (typeof ALL_CURRENT_NODES)[number]>();
    for (const node of ALL_CURRENT_NODES) {
      if (REPLACED.has(node.glyphId)) continue;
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
      const probe = (kind: string, id: string) => host.querySelector(`[data-probe="${kind}"][data-id="${id}"]`);

      const foreignProbes = foreign.map((f) => probe("foreign", f.glyphId)).filter((n): n is Element => n !== null);
      const verdict = await selfTest(foreignProbes, foreignProbes);
      if (cancelled) return;
      setCheck(verdict);
      if (!verdict.ok) return;

      // Everything a candidate is measured against, rasterised once.
      const foreignPx: { name: string; px: Record<Size, Uint8ClampedArray> }[] = [];
      for (const f of foreign) {
        const el = probe("foreign", f.glyphId);
        if (!el) continue;
        const px: Partial<Record<Size, Uint8ClampedArray>> = {};
        for (const s of SIZES) {
          const p = await rasteriseProbe(el, s);
          if (p) px[s] = p;
        }
        if (px[12] && px[32]) foreignPx.push({ name: f.nativeKind, px: px as Record<Size, Uint8ClampedArray> });
      }
      const siblingPx: { name: string; at12: Uint8ClampedArray }[] = [];
      for (const s of SIBLINGS) {
        const el = probe("sibling", s.id);
        const p = el && (await rasteriseProbe(el, 12));
        if (p) siblingPx.push({ name: s.name, at12: p });
      }

      const out: Record<string, Score> = {};
      for (const c of all) {
        const v1: Partial<Record<Size, Uint8ClampedArray>> = {};
        const v2: Partial<Record<Size, Uint8ClampedArray>> = {};
        for (const s of SIZES) {
          const a = probe(`c-v1-${s}`, c.id);
          const b = probe(`c-v2-${s}`, c.id);
          const pa = a && (await rasteriseProbe(a, s));
          const pb = b && (await rasteriseProbe(b, s));
          if (pa) v1[s] = pa;
          if (pb) v2[s] = pb;
        }
        if (!v1[12] || !v2[12] || !v1[32] || !v2[32]) continue;

        const pair = {} as Record<Size, number>;
        const tone = {} as Record<Size, number>;
        for (const s of SIZES) {
          pair[s] = v1[s] && v2[s] ? difference(v1[s]!, v2[s]!) : 0;
          tone[s] = v1[s] && v2[s] ? toneDifference(v1[s]!, v2[s]!) : 0;
        }

        // Family, split two ways: what this candidate is answerable for, and
        // what it merely stands next to.
        let familyWorst = { at12: 1, a: "", b: "" };
        let familyStanding = { at12: 1, a: "", b: "" };
        const members = [
          { name: "Data Page V1", at12: v1[12]!, own: true },
          { name: "Data Page V2", at12: v2[12]!, own: true },
          ...siblingPx.map((s) => ({ ...s, own: false })),
        ];
        for (let i = 0; i < members.length; i += 1) {
          for (let j = i + 1; j < members.length; j += 1) {
            const d = Math.min(
              difference(members[i].at12, members[j].at12),
              toneDifference(members[i].at12, members[j].at12),
            );
            const touches = members[i].own || members[j].own;
            const into = { at12: d, a: members[i].name, b: members[j].name };
            if (touches) {
              if (d < familyWorst.at12) familyWorst = into;
            } else if (d < familyStanding.at12) familyStanding = into;
          }
        }

        let foreignWorst = { at12: 1, name: "", member: "" };
        for (const f of foreignPx) {
          for (const [label, px] of [["V1", v1[12]!], ["V2", v2[12]!]] as const) {
            const d = Math.min(difference(px, f.px[12]), toneDifference(px, f.px[12]));
            if (d < foreignWorst.at12) foreignWorst = { at12: d, name: f.name, member: label };
          }
        }

        out[c.id] = {
          pair,
          tone,
          familyWorst,
          familyStanding,
          foreignWorst,
          inkV1: inkCount(v1[32]!),
          inkV2: inkCount(v2[32]!),
          cov12: coverage(v1[12]!, v2[12]!),
          cov32: coverage(v1[32]!, v2[32]!),
        };
      }
      if (!cancelled) setScores(out);
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [all, foreign]);

  // Best on the failing axis first, but every number stays on screen.
  const ordered = useMemo(() => {
    if (!scores) return all;
    const key = (c: Candidate) => {
      const s = scores[c.id];
      return s ? honest(s, 12) : -1;
    };
    return [...all].sort((x, y) => key(y) - key(x));
  }, [all, scores]);

  const pct = (n: number) => `${(n * 100).toFixed(0)}%`;

  return (
    <div className={`pc${blind ? " is-blind" : ""}`} ref={hostRef}>
      {/* Off-screen probes. Candidates and real glyphs go through one path. */}
      <div className="pc-probes" aria-hidden="true">
        {foreign.map((f) => (
          <span key={f.glyphId} data-probe="foreign" data-id={f.glyphId}>
            <StructureGlyph node={f} size={32} monochrome />
          </span>
        ))}
        {SIBLINGS.map((s) => (
          <span key={s.id} data-probe="sibling" data-id={s.id}>
            <Mark markup={s.markup} size={12} />
          </span>
        ))}
        {all.flatMap((c) =>
          SIZES.flatMap((s) => [
            <span key={`${c.id}-v1-${s}`} data-probe={`c-v1-${s}`} data-id={c.id}>
              <Mark markup={c.v1} size={s} />
            </span>,
            <span key={`${c.id}-v2-${s}`} data-probe={`c-v2-${s}`} data-id={c.id}>
              <Mark markup={c.v2} size={s} />
            </span>,
          ]),
        )}
      </div>

      <header className="pc-head">
        <span>Chooser · one pair</span>
        <h1>Data Page V1 against V2</h1>
        <p>
          The last collision in the structure set, and the one a Render Profile cannot fix: a pair
          already indistinguishable at 32px does not become distinguishable by being redrawn at 12px
          too. The cause is exact — V1's ink is a strict subset of V2's, so everything separating them
          rests on V2's extra header band, and that band is 1.7 units, which is 1.275px at 12px.
          Thickening it to 2.6 was measured and moved the pair by under a point, because a superset is
          still a superset. What a candidate has to produce is <em>mutual</em> difference.
        </p>
        <p className={`pc-check${check && !check.ok ? " is-bad" : ""}`}>
          {check === null ? "checking the instrument…" : `${check.ok ? "Instrument checks out" : "INSTRUMENT BROKEN"} — ${check.note}`}
        </p>
        <div className="pc-controls">
          <button type="button" aria-pressed={blind} onClick={() => setBlind((v) => !v)}>
            Hide labels
          </button>
          <span>
            The only test that finally matters is naming them with the words covered, because in the
            tree the mark is scanned and the label is read second. The <b>strong / workable / fatal</b>{" "}
            chip is an adversarial reviewer's verdict reached before any of this was measured, and it
            disagrees with the measurement often enough to be worth reading — it can see whether a
            mark still says what it has to say, which no rasteriser can.
          </span>
        </div>
      </header>

      {ordered.map((c) => {
        const s = scores?.[c.id];
        const v = s ? verdictOf(s) : null;
        return (
          <article className={`pc-card${c.id === "current" ? " is-current" : ""}`} key={c.id}>
            <header>
              <div className="pc-title">
                <strong>{c.name}</strong>
                <small>{c.angle}</small>
              </div>
              <span className="pc-badges">
                {c.review && c.review !== "shipped" && (
                  <span className={`pc-review is-${c.review}`} title="verdict of an adversarial reviewer, before measurement">
                    {c.review}
                  </span>
                )}
                {v && <span className={`pc-verdict is-${v}`}>{v}</span>}
              </span>
            </header>

            <div className="pc-body">
              <div className="pc-sizes">
                {SIZES.map((size) => (
                  <div className="pc-size" key={size}>
                    <span className="pc-size-label">{size}</span>
                    <div className="pc-duo">
                      <Mark markup={c.v1} size={size} />
                      <Mark markup={c.v2} size={size} />
                    </div>
                    <b className={s && honest(s, size) < FLOOR ? "is-bad" : ""}>{s ? pct(honest(s, size)) : "…"}</b>
                    {s && s.pair[size] - s.tone[size] > TONE_GAP && (
                      <i className="pc-tone-flag" title="silhouette / tone">
                        {pct(s.pair[size])} / {pct(s.tone[size])}
                      </i>
                    )}
                  </div>
                ))}
                {s && (
                  <div className="pc-size">
                    <span className="pc-size-label">where</span>
                    <div className="pc-duo pc-maps">
                      <CoverageMap cov={s.cov12} />
                      <CoverageMap cov={s.cov32} />
                    </div>
                    <b className="pc-legend">12 / 32</b>
                  </div>
                )}
              </div>

              <div className="pc-family">
                <span className="pc-size-label">the five, at 16</span>
                <div className="pc-row">
                  <span className="pc-cell">
                    <Mark markup={SIBLINGS[0].markup} size={16} />
                    <i>Dictionary Page 0</i>
                  </span>
                  <span className="pc-cell">
                    <Mark markup={c.v1} size={16} />
                    <i>Data Page V1</i>
                  </span>
                  <span className="pc-cell">
                    <Mark markup={c.v2} size={16} />
                    <i>Data Page V2</i>
                  </span>
                  <span className="pc-cell">
                    <Mark markup={SIBLINGS[1].markup} size={16} />
                    <i>Index Page</i>
                  </span>
                  <span className="pc-cell">
                    <Mark markup={SIBLINGS[2].markup} size={16} />
                    <i>Unknown Page</i>
                  </span>
                </div>
              </div>
            </div>

            <div className="pc-notes">
              <p className="pc-thesis">{c.thesis}</p>
              <dl>
                <dt>V1 alone</dt>
                <dd>{c.v1Unique}</dd>
                <dt>V2 alone</dt>
                <dd>{c.v2Unique}</dd>
                <dt>Says</dt>
                <dd>{c.semanticArgument}</dd>
                <dt>Against it</dt>
                <dd>{c.weakness}</dd>
                {c.reviewNote && (
                  <>
                    <dt>Reviewer</dt>
                    <dd>{c.reviewNote}</dd>
                  </>
                )}
                {s && (
                  <>
                    <dt>Family floor</dt>
                    <dd className={s.familyWorst.at12 < FLOOR ? "is-bad" : ""}>
                      {pct(s.familyWorst.at12)} at 12px — {s.familyWorst.a} against {s.familyWorst.b}
                      <em>
                        {" "}
                        · worst pair this candidate is answerable for. Standing beside it,{" "}
                        {s.familyStanding.a} against {s.familyStanding.b} at {pct(s.familyStanding.at12)}, which
                        no candidate here causes or can fix.
                      </em>
                    </dd>
                    <dt>Nearest foreign</dt>
                    <dd className={s.foreignWorst.at12 < FLOOR ? "is-bad" : ""}>
                      {pct(s.foreignWorst.at12)} at 12px — {s.foreignWorst.member} against {s.foreignWorst.name}
                    </dd>
                    <dt>Ink at 32</dt>
                    <dd>
                      V1 {s.inkV1} px, V2 {s.inkV2} px
                      {s.inkV1 > 0 && ` — V2 carries ${((s.inkV2 / s.inkV1 - 1) * 100).toFixed(0)}% ${s.inkV2 >= s.inkV1 ? "more" : "less"}`}
                    </dd>
                  </>
                )}
              </dl>
            </div>
          </article>
        );
      })}
    </div>
  );
}

export function PagePairChooserPrototype(): ReactNode {
  return (
    <PrototypeBaseline defaultTone="dark">
      <Chooser />
    </PrototypeBaseline>
  );
}
