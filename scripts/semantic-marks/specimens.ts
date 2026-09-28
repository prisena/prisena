/**
 * The specimen catalog: every mark, at every legal Render Profile, on both
 * surfaces, in the colour it owns, beside the text it ships with.
 *
 * ADR-0098 names specimens as a compiler target. This page is generated from
 * the same catalog the product reads, so what it shows is what ships, and a
 * change to any rendition or seed changes these bytes and trips `marks:check`.
 *
 * It is one file with no script, no font and no external reference, so it can
 * be opened from a checkout and reviewed offline, which is the same constraint
 * the compiler puts on the renditions themselves.
 */

export type SpecimenRendition =
  | { kind: "authored"; svg: string; viewBox: string }
  | { kind: "provider"; provider: string; name: string };

export type SpecimenMark = {
  id: string;
  namespace: string;
  meaning: string;
  mnemonic?: string;
  drawnFor?: readonly string[];
  colorOwner: string | null;
  renditions: Record<string, SpecimenRendition>;
  /** Named states beyond the default rendition; each gets a row of its own. */
  variants?: Record<string, Record<string, SpecimenRendition>>;
};

export type SpecimenInput = {
  surfaces: Record<string, string>;
  /** The neutral ink a mark without a Color Owner is drawn in, per surface. */
  ink: Record<string, string>;
  contrastFloor: number;
  namespaces: Record<string, { renderProfiles: string[]; colorOwner: string; note: string }>;
  marks: readonly SpecimenMark[];
  colours: readonly { id: string; token: string; byTone: Record<string, string>; ratios: Record<string, number> }[];
  structureBindings: readonly { format: string; nativeKind: string; role: string; mark: string }[];
  storageBindings: readonly { namespace: string; sourceIdentity: string; mark: string }[];
  counts: { marks: number; renditions: number };
};

/**
 * The size a profile is authored for. `standard` is one drawing declared for
 * 16px and above (ADR-0101), so it is shown at two sizes to make that claim
 * inspectable rather than asserted; the others are one size each, and the name
 * says which.
 */
export function profileSizes(profile: string): number[] {
  if (profile === "standard") return [16, 24];
  const size = Number(profile.match(/-(\d+)$/)?.[1]);
  if (!Number.isFinite(size) || size <= 0) {
    throw new Error(`profile "${profile}" does not say what size it is authored for`);
  }
  return [size];
}

const escape = (text: string) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** The rendition's own markup, sized and inked, with nothing else changed. */
function drawn(svg: string, size: number, ink: string): string {
  const opened = svg.replace(/^<svg\b([^>]*)>/, (_, attrs: string) =>
    `<svg${attrs} width="${size}" height="${size}" style="color:${ink}" role="img" aria-label="${size}px">`);
  if (opened === svg) throw new Error("rendition does not start with an <svg> element");
  return opened;
}

export function buildSpecimenCatalog(input: SpecimenInput): string {
  const tones = Object.keys(input.surfaces);
  const colourById = new Map(input.colours.map((c) => [c.id, c]));
  const roleByKind = new Map(input.structureBindings.map((b) => [b.nativeKind, b.role]));
  const inkFor = (mark: SpecimenMark, tone: string) =>
    (mark.colorOwner ? colourById.get(mark.colorOwner)?.byTone[tone] : undefined) ?? input.ink[tone];

  const cell = (mark: SpecimenMark, profile: string, renditions: Record<string, SpecimenRendition>) => {
    const rendition = renditions[profile];
    if (rendition.kind === "provider") {
      return `<td class="specimen"><code>${escape(rendition.provider)}/${escape(rendition.name)}</code></td>`;
    }
    const swatches = tones.map((tone) =>
      `<span class="surface" style="background:${input.surfaces[tone]}" title="${escape(tone)} ${escape(input.surfaces[tone])}">${
        profileSizes(profile).map((size) => drawn(rendition.svg, size, inkFor(mark, tone))).join("")
      }</span>`).join("");
    return `<td class="specimen">${swatches}</td>`;
  };

  const beside = (mark: SpecimenMark) => {
    const parts: string[] = [];
    if (mark.mnemonic) parts.push(`<b>${escape(mark.mnemonic)}</b>`);
    for (const identity of mark.drawnFor ?? []) {
      const role = roleByKind.get(identity);
      parts.push(`<code>${escape(identity)}</code>${role ? `<small>${escape(role)}</small>` : ""}`);
    }
    return parts.join("");
  };

  const sections = Object.entries(input.namespaces).map(([nsId, ns]) => {
    const marks = input.marks.filter((m) => m.namespace === nsId);
    // A declared namespace with no marks draws nothing, so it has neither a
    // token to list nor a neutral ink to claim (storage since ADR-0155's P8).
    if (marks.length === 0) {
      return `<section id="${escape(nsId)}">
<h2>${escape(nsId)} <small>0 marks · 0 renditions · colour ${escape(ns.colorOwner)}</small></h2>
<p class="note">${escape(ns.note)}</p>
<p class="note">No marks, so no colour token and no specimen.</p>
</section>`;
    }
    const tokens = input.colours
      .filter((c) => marks.some((m) => m.colorOwner === c.id))
      .map((c) => `<li><code>${escape(c.token)}</code>${tones.map((tone) =>
        ` <span class="chip" style="background:${input.surfaces[tone]};color:${c.byTone[tone]}">${escape(c.byTone[tone])} · ${c.ratios[tone].toFixed(2)}:1</span>`).join("")}</li>`)
      .join("");
    const head = ns.renderProfiles.map((p) => `<th scope="col">${escape(p)}<small>${profileSizes(p).join(" / ")}px</small></th>`).join("");
    const rows = marks.flatMap((mark) => [
      `<tr><th scope="row"><code>${escape(mark.id)}</code><small>${escape(mark.meaning)}</small></th><td class="beside">${beside(mark)}</td>${
        ns.renderProfiles.map((p) => cell(mark, p, mark.renditions)).join("")
      }</tr>`,
      // A variant is the same mark in another state, so it sits under the
      // mark's own row and names only the state.
      ...Object.entries(mark.variants ?? {}).map(([variant, renditions]) =>
        `<tr class="variant"><th scope="row"><code>${escape(mark.id)}</code><small>variant <b>${escape(variant)}</b></small></th><td class="beside"></td>${
          ns.renderProfiles.map((p) => cell(mark, p, renditions)).join("")
        }</tr>`),
    ]).join("\n");
    return `<section id="${escape(nsId)}">
<h2>${escape(nsId)} <small>${marks.length} marks · ${marks.length * ns.renderProfiles.length} renditions · colour ${escape(ns.colorOwner)}</small></h2>
<p class="note">${escape(ns.note)}</p>
${tokens ? `<ul class="tokens">${tokens}</ul>` : `<p class="note">No colour token: drawn in the surface's neutral ink, ${tones.map((t) => `${escape(t)} ${escape(input.ink[t])}`).join(" and ")}.</p>`}
<table>
<thead><tr><th scope="col">mark</th><th scope="col">beside</th>${head}</tr></thead>
<tbody>
${rows}
</tbody>
</table>
</section>`;
  });

  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Prisena Semantic Mark specimens — graph __HASH__</title>
<style>
  :root { color-scheme: light; }
  body { margin: 0; padding: 24px 32px 64px; color: #1b1f26; background: #eef1f5; font: 13px/1.5 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11px; }
  h1 { margin: 0; font-size: 22px; letter-spacing: -.02em; }
  h2 { margin: 36px 0 4px; font-size: 16px; }
  h2 small, th small { display: block; color: #5a626d; font-size: 11px; font-weight: 400; }
  p.note { max-width: 90ch; margin: 4px 0 10px; color: #5a626d; }
  ul.tokens { margin: 0 0 12px; padding: 0; list-style: none; }
  ul.tokens li { margin: 2px 0; }
  .chip { display: inline-block; padding: 1px 6px; border-radius: 3px; font: 11px ui-monospace, SFMono-Regular, Menlo, monospace; }
  table { border-collapse: collapse; background: #ffffff; border: 1px solid rgb(0 0 0 / 16%); }
  th, td { padding: 6px 10px; border-bottom: 1px solid rgb(0 0 0 / 10%); text-align: left; vertical-align: middle; }
  thead th { color: #5a626d; font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: .06em; }
  tbody th { font-weight: 400; }
  tr.variant th { padding-left: 24px; }
  tr.variant th small b { color: #1b1f26; font-weight: 600; }
  tbody th small { display: block; max-width: 40ch; color: #5a626d; font-size: 11px; }
  td.beside b { display: inline-block; margin-right: 8px; font: 600 12px ui-monospace, SFMono-Regular, Menlo, monospace; }
  td.beside code { display: inline-block; margin: 1px 8px 1px 0; }
  td.beside small { color: #767e89; font-size: 10px; margin-right: 8px; }
  td.specimen { white-space: nowrap; }
  .surface { display: inline-flex; align-items: center; gap: 10px; margin-right: 4px; padding: 8px 10px; border-radius: 4px; vertical-align: middle; }
  .surface svg { display: block; }
</style>
</head>
<body>
<header>
<h1>Semantic Mark specimens</h1>
<p class="note">Generated by <code>scripts/semantic-marks/compile.ts</code> from <code>design/icon-system</code>. Do not edit; run <code>bun run marks:write</code> after changing the source graph. Graph <code>__HASH__</code>: ${input.counts.marks} marks, ${input.counts.renditions} renditions. Each cell is the authored rendition for that Render Profile, at the size the profile is authored for, on the ${tones.map((t) => `${escape(t)} surface ${escape(input.surfaces[t])}`).join(" and the ")}, in the colour the mark's Color Owner derives against that surface (floor ${input.contrastFloor}:1) or in neutral ink where the namespace spends none. No cell is another cell scaled.</p>
</header>
${sections.join("\n")}
</body>
</html>
`;
}
