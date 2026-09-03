/**
 * The Semantic Mark Compiler.
 *
 * ADR-0087 gives this two jobs and exactly two entry points. It validates the
 * source graph under `design/icon-system/`, and it compiles that graph into the
 * outputs consumers read. `check` reports and writes nothing; `write` produces
 * every output or none of them.
 *
 * The all-or-nothing part is not ceremony. A registry that half-published would
 * leave the repository in a state where the generated catalog names a mark whose
 * colour token was not emitted, and the failure would surface as a missing
 * variable at runtime rather than as a compiler error. So every output is built
 * and every rule is run before anything reaches disk.
 *
 * What it deliberately does NOT do: migrate callers. ADR-0087 keeps ADR-0032's
 * local `WorkbenchIcon` seam in force and says the generated interface "does not
 * authorize a repository-wide caller migration". The generated module is
 * therefore a catalog nothing imports yet, and that is the correct state for it
 * to be in.
 *
 *   bun run scripts/semantic-marks/compile.ts check
 *   bun run scripts/semantic-marks/compile.ts write
 */
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { contrastRatio, deriveTargetColour, hexToRgb } from "./oklab";

const ROOT = "design/icon-system";
const OUT_TS = "src/generated/semanticMarks.ts";
const OUT_CSS = "src/generated/semanticMarks.css";
const OUT_AUDIT = "design/icon-system/audit.json";

type Rendition =
  | { kind: "authored"; source: string }
  | { kind: "provider"; provider: string; name: string };

type Mark = {
  id: string;
  namespace: string;
  meaning: string;
  mnemonic?: string;
  colorOwner: string | null;
  drawnFor?: string[];
  renditions: Record<string, Rendition>;
};

type Namespace = {
  admitted: boolean;
  renderProfiles: string[];
  colorOwner: "per-mark" | "per-namespace" | "none";
  /** Present when colorOwner is per-namespace: the colour groups marks may claim. */
  colours?: Record<string, { seed: string }>;
  decisions: string[];
  note: string;
};

type Registry = {
  schemaVersion: number;
  surfaces: Record<string, string>;
  contrastFloor: number;
  namespaces: Record<string, Namespace>;
};

const read = <T,>(rel: string): T => JSON.parse(readFileSync(join(ROOT, rel), "utf8")) as T;

/** A problem that stops publication. Collected rather than thrown, so one run reports everything. */
type Violation = { rule: string; where: string; detail: string };

// ------------------------------------------------------------------ load ----

function loadMarks(registry: Registry) {
  const marks: { mark: Mark; dir: string }[] = [];
  // A mark is any directory holding a mark.json, at any depth. Storage groups
  // its families under a sub-namespace — `storage/compression-codec/lz77` — and
  // the canonical id rule already joins every segment after the namespace, so
  // nesting needs no special case anywhere else.
  const walk = (dir: string) => {
    const file = join(dir, "mark.json");
    if (existsSync(file)) {
      marks.push({ mark: JSON.parse(readFileSync(file, "utf8")) as Mark, dir });
      return;
    }
    for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (entry.isDirectory()) walk(join(dir, entry.name));
    }
  };
  for (const ns of Object.keys(registry.namespaces)) {
    const base = join(ROOT, "marks", ns);
    if (existsSync(base)) walk(base);
  }
  return marks;
}

// ----------------------------------------------------------------- rules ----

/**
 * SVG safety, checked on the source rather than trusted.
 *
 * These files are optically authored by hand and pass through a compiler into
 * the product, which is exactly the shape of supply chain where a script tag or
 * an external reference should never be able to arrive unnoticed.
 */
const UNSAFE: { pattern: RegExp; what: string }[] = [
  { pattern: /<script\b/i, what: "a <script> element" },
  { pattern: /<foreignObject\b/i, what: "a <foreignObject> element" },
  { pattern: /\son[a-z]+\s*=/i, what: "an inline event handler" },
  { pattern: /(href|xlink:href)\s*=\s*"(?!#)[^"]*"/i, what: "an external reference" },
  { pattern: /<!ENTITY/i, what: "an entity declaration" },
  { pattern: /url\(\s*['"]?(?!#)/i, what: "an external url()" },
];

function validate(registry: Registry, marks: { mark: Mark; dir: string }[]) {
  const violations: Violation[] = [];
  const fail = (rule: string, where: string, detail: string) => violations.push({ rule, where, detail });

  const retired = new Set(read<{ retired: string[] }>("tombstones.json").retired);
  const seen = new Set<string>();

  for (const { mark, dir } of marks) {
    const where = relative(ROOT, dir);
    const ns = registry.namespaces[mark.namespace];
    if (!ns) {
      fail("namespace-declared", where, `namespace "${mark.namespace}" is not in the registry`);
      continue;
    }

    // Stable IDs derive from canonical paths, so the path and the id cannot
    // drift. `marks/<namespace>/<slug>` derives `<namespace>.<slug>`.
    //
    // The first version of this sliced one path segment instead of two and so
    // derived `structure.structure.stripe`, and carried an exemption for
    // `target.*` that made the eight target marks pass while all fifty
    // structure marks failed. The exemption was hiding the bug rather than
    // describing a real difference — with the slice corrected both namespaces
    // satisfy the same rule, and the rule has no exceptions.
    const expected = `${mark.namespace}.${where.split("/").slice(2).join(".")}`;
    if (mark.id !== expected) {
      fail("id-canonical", where, `id "${mark.id}" does not match its path, which derives "${expected}"`);
    }
    if (seen.has(mark.id)) fail("id-unique", where, `id "${mark.id}" is claimed twice`);
    seen.add(mark.id);
    if (retired.has(mark.id)) fail("id-not-reused", where, `id "${mark.id}" is tombstoned and may never be claimed again`);

    if (!ns.admitted) continue;

    // Every legal profile has an explicit rendition or a fixed provider. A
    // missing entry is the implicit cross-profile fallback ADR-0087 forbids.
    for (const profile of ns.renderProfiles) {
      const r = mark.renditions[profile];
      if (!r) {
        fail("profile-coverage", where, `no rendition for profile "${profile}"; ADR-0087 forbids falling back to another profile`);
        continue;
      }
      if (r.kind === "authored") {
        const svgPath = join(dir, r.source);
        if (!existsSync(svgPath)) {
          fail("rendition-present", where, `profile "${profile}" names ${r.source}, which does not exist`);
          continue;
        }
        const svg = readFileSync(svgPath, "utf8");
        for (const u of UNSAFE) if (u.pattern.test(svg)) fail("svg-safety", `${where}/${r.source}`, `contains ${u.what}`);
        if (!/viewBox="/.test(svg)) fail("svg-safety", `${where}/${r.source}`, "has no viewBox, so it cannot be sized by a consumer");
      } else if (!r.provider || !r.name) {
        fail("rendition-present", where, `profile "${profile}" declares a provider with no provider or name`);
      }
    }
    for (const profile of Object.keys(mark.renditions)) {
      if (!ns.renderProfiles.includes(profile)) {
        fail("profile-declared", where, `rendition "${profile}" is not a legal profile of namespace "${mark.namespace}"`);
      }
    }

    // Provenance is not optional: a mark whose origin is unrecorded cannot be
    // audited later, and half of these carry a third party's brand seed.
    const prov = join(dir, "provenance.json");
    if (!existsSync(prov)) fail("provenance", where, "has no provenance.json");
    else if (!(JSON.parse(readFileSync(prov, "utf8")).decisions ?? []).length) {
      fail("provenance", where, "provenance.json names no decision");
    }

    // Colour, where the namespace says a mark owns one.
    if (ns.colorOwner === "per-mark") {
      const colorFile = join(dir, "color.json");
      if (!existsSync(colorFile)) {
        fail("colour-owned", where, `namespace "${mark.namespace}" gives each mark a colour, and this has no color.json`);
      } else {
        const { seed } = JSON.parse(readFileSync(colorFile, "utf8")) as { seed: string };
        for (const [tone, surface] of Object.entries(registry.surfaces)) {
          const value = deriveTargetColour(seed, surface, registry.contrastFloor);
          const ratio = contrastRatio(hexToRgb(value), hexToRgb(surface));
          if (ratio + 1e-9 < registry.contrastFloor) {
            fail("contrast-floor", where, `derived ${value} on ${tone} reaches only ${ratio.toFixed(2)}:1`);
          }
        }
      }
    } else if (ns.colorOwner === "per-namespace") {
      // ADR-0093: storage spends one colour per namespace rather than per
      // family, so a mark names the group it belongs to and cannot invent one.
      if (!ns.colours || !mark.colorOwner || !(mark.colorOwner in ns.colours)) {
        fail(
          "colour-owned",
          where,
          `colorOwner "${mark.colorOwner}" is not one of namespace "${mark.namespace}"'s colour groups (${Object.keys(ns.colours ?? {}).join(", ") || "none declared"})`,
        );
      }
    } else if (ns.colorOwner === "none" && mark.colorOwner !== null) {
      fail("colour-owned", where, `namespace "${mark.namespace}" spends no colour, so colorOwner must be null`);
    }
  }

  for (const [nsId, ns] of Object.entries(registry.namespaces)) {
    if (!ns.admitted || ns.colorOwner !== "per-namespace") continue;
    for (const [group, { seed }] of Object.entries(ns.colours ?? {})) {
      for (const [tone, surface] of Object.entries(registry.surfaces)) {
        const value = deriveTargetColour(seed, surface, registry.contrastFloor);
        const ratio = contrastRatio(hexToRgb(value), hexToRgb(surface));
        if (ratio + 1e-9 < registry.contrastFloor) {
          fail("contrast-floor", `registry.json ${nsId}`, `${group} derived ${value} on ${tone} reaches only ${ratio.toFixed(2)}:1`);
        }
      }
    }
  }

  // Bindings resolve, and no two kinds of one format share a mark (ADR-0092).
  const structure = read<{ bindings: { format: string; nativeKind: string; role: string; mark: string }[] }>("bindings/structure.json");
  const perFormat = new Map<string, Map<string, string>>();
  for (const b of structure.bindings) {
    if (!seen.has(b.mark)) fail("binding-resolves", "bindings/structure.json", `${b.format}.${b.nativeKind} names unknown mark "${b.mark}"`);
    const inFormat = perFormat.get(b.format) ?? new Map<string, string>();
    const clash = inFormat.get(b.mark);
    if (clash) {
      fail("within-format-unique", "bindings/structure.json", `${b.format} draws both ${clash} and ${b.nativeKind} with "${b.mark}"; these stand side by side in one tree`);
    }
    inFormat.set(b.mark, b.nativeKind);
    perFormat.set(b.format, inFormat);
  }
  const target = read<{ bindings: Record<string, string> }>("bindings/target.json");
  for (const [kind, markId] of Object.entries(target.bindings)) {
    if (!seen.has(markId)) fail("binding-resolves", "bindings/target.json", `${kind} names unknown mark "${markId}"`);
  }

  const storage = existsSync(join(ROOT, "bindings/storage.json"))
    ? read<{ bindings: { namespace: string; sourceIdentity: string; mark: string }[] }>("bindings/storage.json")
    : { bindings: [] };
  const claimed = new Set<string>();
  for (const b of storage.bindings) {
    if (!seen.has(b.mark)) {
      fail("binding-resolves", "bindings/storage.json", `${b.namespace}.${b.sourceIdentity} names unknown mark "${b.mark}"`);
    }
    // A source identity is a fact and may be bound once. Several may share a
    // drawing under ADR-0093, but binding one twice would mean the vocabulary
    // disagrees with itself about what it is.
    const key = `${b.namespace}.${b.sourceIdentity}`;
    if (claimed.has(key)) fail("binding-unique", "bindings/storage.json", `${key} is bound twice`);
    claimed.add(key);
  }

  // `drawnFor` and the bindings state the same fact twice, so they can disagree.
  // Rebinding one codec to a different family while its old mark still listed it
  // produced exactly that, and every structural rule stayed green — the counts
  // were right, the ids resolved, and the two files simply contradicted each
  // other. Duplication the registry does not check is duplication that drifts.
  // Keyed by sub-namespace and identity, not identity alone. `other` exists in
  // all three storage sub-namespaces, so a bare key collides and the last write
  // wins — which is how the first version of this rule reported a contradiction
  // in a graph that had none.
  const boundTo = new Map<string, string>();
  for (const b of storage.bindings) boundTo.set(`${b.namespace}.${b.sourceIdentity}`, b.mark);
  for (const { mark, dir } of marks) {
    if (mark.namespace !== "storage" || !mark.drawnFor) continue;
    const group = mark.id.split(".")[1];
    for (const identity of mark.drawnFor) {
      const actual = boundTo.get(`${group}.${identity}`);
      if (actual === undefined) {
        fail("drawn-for-agrees", relative(ROOT, dir), `claims to draw "${identity}", which no binding names`);
      } else if (actual !== mark.id) {
        fail("drawn-for-agrees", relative(ROOT, dir), `claims to draw "${identity}", but the bindings send it to "${actual}"`);
      }
    }
  }

  return { violations, structure, target, storage };
}

// --------------------------------------------------------------- compile ----

function compile(registry: Registry, marks: { mark: Mark; dir: string }[], bindings: ReturnType<typeof validate>) {
  const admitted = marks
    .filter(({ mark }) => registry.namespaces[mark.namespace]?.admitted)
    .sort((a, b) => a.mark.id.localeCompare(b.mark.id));

  const colours: { id: string; token: string; byTone: Record<string, string> }[] = [];
  for (const ns of Object.values(registry.namespaces)) {
    if (!ns.admitted || ns.colorOwner !== "per-namespace") continue;
    for (const [group, { seed }] of Object.entries(ns.colours ?? {})) {
      const byTone: Record<string, string> = {};
      for (const [tone, surface] of Object.entries(registry.surfaces)) {
        byTone[tone] = deriveTargetColour(seed, surface, registry.contrastFloor);
      }
      colours.push({ id: group, token: `--mark-${group.replace(/\./g, "-")}`, byTone });
    }
  }
  for (const { mark, dir } of admitted) {
    if (registry.namespaces[mark.namespace].colorOwner !== "per-mark") continue;
    const { seed } = JSON.parse(readFileSync(join(dir, "color.json"), "utf8")) as { seed: string };
    const byTone: Record<string, string> = {};
    for (const [tone, surface] of Object.entries(registry.surfaces)) {
      byTone[tone] = deriveTargetColour(seed, surface, registry.contrastFloor);
    }
    colours.push({ id: mark.id, token: `--mark-${mark.id.replace(/\./g, "-")}`, byTone });
  }

  colours.sort((a, b) => a.id.localeCompare(b.id));

  const catalog = admitted.map(({ mark, dir }) => ({
    id: mark.id,
    namespace: mark.namespace,
    meaning: mark.meaning,
    ...(mark.mnemonic ? { mnemonic: mark.mnemonic } : {}),
    ...(mark.drawnFor?.length ? { drawnFor: mark.drawnFor } : {}),
    colorOwner: mark.colorOwner,
    renditions: Object.fromEntries(
      Object.entries(mark.renditions)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([profile, r]) => [
          profile,
          r.kind === "authored"
            ? { kind: "authored" as const, svg: readFileSync(join(dir, r.source), "utf8").trim() }
            : { kind: "provider" as const, provider: r.provider, name: r.name },
        ]),
    ),
  }));

  const banner = (hash: string) => `// Generated by scripts/semantic-marks/compile.ts from design/icon-system.
// Do not edit. Run \`bun run marks:write\` after changing the source graph;
// \`bun run marks:check\` fails if this file has drifted from it.
// graph ${hash}
`;

  const ts = `${banner("__HASH__")}
/** One mark's drawing at one Render Profile. */
export type SemanticMarkRendition =
  | { readonly kind: "authored"; readonly svg: string }
  | { readonly kind: "provider"; readonly provider: string; readonly name: string };

/**
 * A compiled semantic mark.
 *
 * \`renditions\` is total over its namespace's legal profiles — the compiler
 * refuses to publish a catalog where one is missing, so a consumer never has to
 * decide what to do about an absent profile and never scales one into another.
 */
export interface SemanticMark {
  readonly id: string;
  readonly namespace: string;
  readonly meaning: string;
  readonly mnemonic?: string;
  /** Every source identity this one drawing serves. Shared under ADR-0092 and ADR-0093. */
  readonly drawnFor?: readonly string[];
  readonly colorOwner: string | null;
  readonly renditions: Readonly<Record<string, SemanticMarkRendition>>;
}

export const SEMANTIC_MARKS: readonly SemanticMark[] = ${JSON.stringify(catalog, null, 2)};

export const SEMANTIC_MARK_BY_ID: Readonly<Record<string, SemanticMark>> =
  Object.fromEntries(SEMANTIC_MARKS.map((m) => [m.id, m]));

/** Target kind to mark id, as the Format Adapter resolves it. */
export const TARGET_MARK_BY_KIND: Readonly<Record<string, string>> = ${JSON.stringify(bindings.target.bindings, null, 2)};

/** Native Kind to mark id, per format. */
export const STRUCTURE_MARK_BINDINGS: readonly {
  readonly format: string;
  readonly nativeKind: string;
  readonly role: string;
  readonly mark: string;
}[] = ${JSON.stringify(bindings.structure.bindings, null, 2)};

/** Storage source identity to mark id, per sub-namespace. */
export const STORAGE_MARK_BINDINGS: readonly {
  readonly namespace: string;
  readonly sourceIdentity: string;
  readonly mark: string;
}[] = ${JSON.stringify(bindings.storage.bindings, null, 2)};
`;

  const cssBody = Object.entries(registry.surfaces)
    .map(([tone, surface]) => {
      const sel = tone === "dark" ? ":root" : `[data-theme="${tone}"]`;
      const lines = colours.map((c) => `  ${c.token}: ${c.byTone[tone]};`).join("\n");
      return `/* Derived against ${surface}, floor ${registry.contrastFloor}:1. */\n${sel} {\n${lines}\n}`;
    })
    .join("\n\n");
  const css = `/* Generated by scripts/semantic-marks/compile.ts from design/icon-system.
   Do not edit. Run \`bun run marks:write\` after changing the source graph.
   graph __HASH__ */

${cssBody}
`;

  const audit = {
    schemaVersion: registry.schemaVersion,
    namespaces: Object.fromEntries(
      Object.entries(registry.namespaces).map(([id, ns]) => [
        id,
        {
          admitted: ns.admitted,
          profiles: ns.renderProfiles,
          marks: admitted.filter(({ mark }) => mark.namespace === id).length,
          renditions: admitted.filter(({ mark }) => mark.namespace === id).length * ns.renderProfiles.length,
        },
      ]),
    ),
    sharedMarks: bindings.structure.bindings.reduce<Record<string, string[]>>((acc, b) => {
      acc[b.mark] = [...new Set([...(acc[b.mark] ?? []), b.format])];
      return acc;
    }, {}),
    /**
     * How close the derived colours sit to each other, reported and not enforced.
     *
     * A rule here would contradict an accepted decision. ADR-0089 makes the
     * mnemonic carry identity precisely because hue does not: five of the eight
     * derive to a blue, and the letters are what tell them apart. So the fact is
     * published — a reviewer can see that Avro and Paimon are 28 apart in dark —
     * without the compiler pretending it is a defect.
     */
    colourProximity: Object.fromEntries(
      Object.keys(registry.surfaces).map((tone) => {
        const pairs: { a: string; b: string; distance: number }[] = [];
        for (let i = 0; i < colours.length; i += 1) {
          for (let j = i + 1; j < colours.length; j += 1) {
            const x = hexToRgb(colours[i].byTone[tone]) as unknown as number[];
            const y = hexToRgb(colours[j].byTone[tone]) as unknown as number[];
            pairs.push({
              a: colours[i].id,
              b: colours[j].id,
              distance: Number(Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]).toFixed(1)),
            });
          }
        }
        pairs.sort((p, q) => p.distance - q.distance);
        return [tone, pairs.slice(0, 3)];
      }),
    ),
    colours: colours.map((c) => ({
      id: c.id,
      token: c.token,
      ...Object.fromEntries(
        Object.entries(c.byTone).map(([tone, value]) => [
          tone,
          { value, ratio: Number(contrastRatio(hexToRgb(value), hexToRgb(registry.surfaces[tone])).toFixed(2)) },
        ]),
      ),
    })),
  };

  const hash = createHash("sha256")
    .update(JSON.stringify({ catalog, colours, bindings: bindings.structure.bindings, target: bindings.target.bindings }))
    .digest("hex")
    .slice(0, 16);

  return {
    hash,
    outputs: [
      { path: OUT_TS, body: ts.replaceAll("__HASH__", hash) },
      { path: OUT_CSS, body: css.replaceAll("__HASH__", hash) },
      { path: OUT_AUDIT, body: `${JSON.stringify({ graph: hash, ...audit }, null, 2)}\n` },
    ],
  };
}

// ------------------------------------------------------------------ main ----

const mode = process.argv[2];
if (mode !== "check" && mode !== "write") {
  console.error("usage: compile.ts <check|write>");
  process.exit(2);
}

const registry = read<Registry>("registry.json");
const marks = loadMarks(registry);
const bindings = validate(registry, marks);

if (bindings.violations.length > 0) {
  console.error(`${bindings.violations.length} violation(s); nothing published.\n`);
  for (const v of bindings.violations) console.error(`  [${v.rule}] ${v.where}\n      ${v.detail}`);
  process.exit(1);
}

const built = compile(registry, marks, bindings);

if (mode === "check") {
  const drifted = built.outputs.filter((o) => !existsSync(o.path) || readFileSync(o.path, "utf8") !== o.body);
  if (drifted.length > 0) {
    console.error(`graph ${built.hash}: ${drifted.length} generated file(s) have drifted from the source graph:`);
    for (const d of drifted) console.error(`  ${d.path}`);
    console.error("\nrun: bun run marks:write");
    process.exit(1);
  }
  const counts = Object.entries(registry.namespaces)
    .map(([id, ns]) => `${id} ${ns.admitted ? marks.filter((m) => m.mark.namespace === id).length : "not admitted"}`)
    .join(", ");
  console.log(`graph ${built.hash}: ${marks.length} marks, no violations, generated output current (${counts})`);
} else {
  // Nothing reaches disk until every output is built, which is the whole point
  // of assembling them in memory first.
  for (const o of built.outputs) {
    mkdirSync(join(o.path, ".."), { recursive: true });
    writeFileSync(o.path, o.body);
  }
  console.log(`graph ${built.hash}: wrote ${built.outputs.map((o) => o.path).join(", ")}`);
}
