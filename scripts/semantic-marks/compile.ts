/**
 * The Semantic Mark Compiler.
 *
 * ADR-0098 gives this two jobs and exactly two entry points. It validates the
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
 * What it deliberately does NOT do: migrate callers. ADR-0098 keeps ADR-0032's
 * local `WorkbenchIcon` seam in force and says the generated interface "does not
 * authorize a repository-wide caller migration". The generated module is read
 * behind that seam — `WorkbenchIcon` for every bound name, `Glyphs.tsx` for
 * the hand-drawn Workbench marks, each by a fixed id, `storageMarkAdapter` for
 * Data Type, Value Encoding and Compression Codec — and by the Inspection
 * Document renderer, which draws the Semantic Mark IDs a Format Adapter
 * classified its typed facts into before presentation. Nothing asks for a mark
 * by anything other than a name, a fixed id, a typed source token or an id an
 * Adapter classified.
 *
 *   bun run scripts/semantic-marks/compile.ts check
 *   bun run scripts/semantic-marks/compile.ts write
 */
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, relative } from "node:path";
import { contrastRatio, deriveTargetColour, hexToRgb } from "./oklab";
import { buildSpecimenCatalog, profileSizes } from "./specimens";

const ROOT = "design/icon-system";
const OUT_TS = "src/generated/semanticMarks.ts";
const OUT_CSS = "src/generated/semanticMarks.css";
const OUT_AUDIT = "design/icon-system/audit.json";
const OUT_SPECIMENS = "design/icon-system/specimens.html";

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
  /**
   * Named states of the one mark — a disclosure expanded, a sort descending —
   * each covering the namespace's profiles like the default rendition does.
   * A variant changes geometry and never the id or the Color Owner (#203).
   */
  variants?: Record<string, Record<string, Rendition>>;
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
  /** What the specimen catalog draws a colourless mark in, per surface. */
  specimen: { ink: Record<string, string>; note?: string };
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
/**
 * The glyphs the pinned Codicons package actually ships, read from its
 * stylesheet. A provider rendition names one of these; a typo would otherwise
 * publish a mark that renders as an empty span, which nothing else catches.
 */
const CODICON_CSS = "node_modules/@vscode/codicons/dist/codicon.css";
const codiconNames = (): Set<string> | null => {
  if (!existsSync(CODICON_CSS)) return null;
  return new Set([...readFileSync(CODICON_CSS, "utf8").matchAll(/\.codicon-([a-z0-9-]+):before/g)].map((m) => m[1]));
};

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

  // The registry migrates through sequential N → N+1 transformations, so a
  // version this compiler does not know is refused rather than read as if it
  // were the one it does (#203, ADR-0098).
  if (registry.schemaVersion !== 1) {
    fail("schema-version", "registry.json", `schemaVersion ${String(registry.schemaVersion)} is not 1, the only version this compiler reads`);
  }

  const retired = new Set(read<{ retired: string[] }>("tombstones.json").retired);
  const seen = new Set<string>();
  const codicons = codiconNames();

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
    // missing entry is the implicit cross-profile fallback ADR-0098 forbids.
    // A variant is held to exactly the same rule, because a state with no
    // drawing at some profile would fall back to the default state silently.
    const checkRenditions = (renditions: Record<string, Rendition>, label: string, rule: string) => {
      for (const profile of ns.renderProfiles) {
        const r = renditions[profile];
        if (!r) {
          fail(rule, where, `${label} has no rendition for profile "${profile}"; ADR-0098 forbids falling back to another profile`);
          continue;
        }
        if (r.kind === "authored") {
          const svgPath = join(dir, r.source);
          if (!existsSync(svgPath)) {
            fail("rendition-present", where, `${label} profile "${profile}" names ${r.source}, which does not exist`);
            continue;
          }
          const svg = readFileSync(svgPath, "utf8");
          for (const u of UNSAFE) if (u.pattern.test(svg)) fail("svg-safety", `${where}/${r.source}`, `contains ${u.what}`);
          if (!/viewBox="/.test(svg)) fail("svg-safety", `${where}/${r.source}`, "has no viewBox, so it cannot be sized by a consumer");
        } else if (!r.provider || !r.name) {
          fail("rendition-present", where, `${label} profile "${profile}" declares a provider with no provider or name`);
        } else if (r.provider !== "codicon") {
          fail("provider-known", where, `${label} names provider "${r.provider}"; the only pinned provider is codicon`);
        } else if (codicons === null) {
          fail("provider-known", where, `${label} names codicon "${r.name}", but ${CODICON_CSS} is not installed to check it against; run bun install`);
        } else if (!codicons.has(r.name)) {
          fail("provider-known", where, `${label} names codicon "${r.name}", which @vscode/codicons does not ship`);
        }
      }
      for (const profile of Object.keys(renditions)) {
        if (!ns.renderProfiles.includes(profile)) {
          fail("profile-declared", where, `${label} rendition "${profile}" is not a legal profile of namespace "${mark.namespace}"`);
        }
      }
    };
    checkRenditions(mark.renditions, "the default rendition", "profile-coverage");
    for (const [variant, renditions] of Object.entries(mark.variants ?? {})) {
      if (!/^[a-z][a-z0-9-]*$/.test(variant)) fail("variant-named", where, `variant "${variant}" is not a kebab-case name`);
      checkRenditions(renditions, `variant "${variant}"`, "variant-coverage");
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
      // A storage mark names a declared colour group: Data Type families and
      // the codec/encoding namespaces have their own owners (ADR-0107).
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

  // The specimen catalog needs a neutral ink per surface for the namespaces
  // that spend no colour, and that ink has to be legible on the surface it is
  // named for, or the catalog would show structure marks nobody could read.
  for (const [tone, surface] of Object.entries(registry.surfaces)) {
    const ink = registry.specimen?.ink?.[tone];
    if (!ink || !/^#[0-9a-f]{6}$/i.test(ink)) {
      fail("specimen-ink", "registry.json specimen", `no six-digit hex ink for surface "${tone}"`);
      continue;
    }
    const ratio = contrastRatio(hexToRgb(ink), hexToRgb(surface));
    if (ratio + 1e-9 < registry.contrastFloor) {
      fail("specimen-ink", "registry.json specimen", `ink ${ink} on ${tone} reaches only ${ratio.toFixed(2)}:1`);
    }
  }
  // And every legal profile has to say what size it is authored for, because
  // the catalog draws each rendition at that size and never guesses one.
  for (const [nsId, ns] of Object.entries(registry.namespaces)) {
    if (!ns.admitted) continue;
    for (const profile of ns.renderProfiles) {
      try {
        profileSizes(profile);
      } catch (error) {
        fail("profile-sized", `registry.json ${nsId}`, (error as Error).message);
      }
    }
  }

  // Bindings resolve, and no two kinds of one format share a mark (ADR-0103).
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

  // The Shell's icon names (ADR-0032's vocabulary) resolve to marks, and the
  // generated table is what `WorkbenchIcon` derives its name type from, so a
  // name here is the only way a name comes to exist.
  const workbench = existsSync(join(ROOT, "bindings/workbench.json"))
    ? read<{ bindings: Record<string, string> }>("bindings/workbench.json")
    : { bindings: {} };
  for (const [name, markId] of Object.entries(workbench.bindings)) {
    if (!/^[a-z][A-Za-z0-9]*$/.test(name)) fail("binding-named", "bindings/workbench.json", `"${name}" is not a camelCase icon name`);
    if (!seen.has(markId)) fail("binding-resolves", "bindings/workbench.json", `${name} names unknown mark "${markId}"`);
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
    // drawing under ADR-0104, but binding one twice would mean the vocabulary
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
  // A Structure mark states the native kinds it draws the same way. This held
  // only for storage until ADR-0155's phase P8 briefly removed Parquet's
  // native-kind rows (restored the same day), which showed that a Column Chunk
  // mark could keep claiming `parquet.ColumnChunk` with nothing to contradict it.
  for (const { mark, dir } of marks) {
    if (mark.namespace !== "structure" || !mark.drawnFor) continue;
    for (const identity of mark.drawnFor) {
      const actual = structure.bindings.filter((b) => b.nativeKind === identity).map((b) => b.mark);
      if (actual.length === 0) {
        fail("drawn-for-agrees", relative(ROOT, dir), `claims to draw "${identity}", which no binding names`);
      } else if (!actual.includes(mark.id)) {
        fail("drawn-for-agrees", relative(ROOT, dir), `claims to draw "${identity}", but the bindings send it to "${actual.join('", "')}"`);
      }
    }
  }

  return { violations, structure, target, storage, workbench };
}

// --------------------------------------------------------------- compile ----

function compile(registry: Registry, marks: { mark: Mark; dir: string }[], bindings: ReturnType<typeof validate>) {
  const admitted = marks
    .filter(({ mark }) => registry.namespaces[mark.namespace]?.admitted)
    .sort((a, b) => a.mark.id.localeCompare(b.mark.id));

  const colours: { id: string; token: string; byTone: Record<string, string>; ratios: Record<string, number> }[] = [];
  const ratiosOf = (byTone: Record<string, string>) =>
    Object.fromEntries(
      Object.entries(byTone).map(([tone, value]) => [
        tone,
        Number(contrastRatio(hexToRgb(value), hexToRgb(registry.surfaces[tone])).toFixed(2)),
      ]),
    );
  for (const ns of Object.values(registry.namespaces)) {
    if (!ns.admitted || ns.colorOwner !== "per-namespace") continue;
    for (const [group, { seed }] of Object.entries(ns.colours ?? {})) {
      const byTone: Record<string, string> = {};
      for (const [tone, surface] of Object.entries(registry.surfaces)) {
        byTone[tone] = deriveTargetColour(seed, surface, registry.contrastFloor);
      }
      colours.push({ id: group, token: `--mark-${group.replace(/\./g, "-")}`, byTone, ratios: ratiosOf(byTone) });
    }
  }
  for (const { mark, dir } of admitted) {
    if (registry.namespaces[mark.namespace].colorOwner !== "per-mark") continue;
    const { seed } = JSON.parse(readFileSync(join(dir, "color.json"), "utf8")) as { seed: string };
    const byTone: Record<string, string> = {};
    for (const [tone, surface] of Object.entries(registry.surfaces)) {
      byTone[tone] = deriveTargetColour(seed, surface, registry.contrastFloor);
    }
    colours.push({ id: mark.id, token: `--mark-${mark.id.replace(/\./g, "-")}`, byTone, ratios: ratiosOf(byTone) });
  }

  colours.sort((a, b) => a.id.localeCompare(b.id));

  // An authored rendition carries its own viewBox out, so a consumer that
  // wraps the inner markup in an element of its own sizes it to the drawing
  // rather than to an assumed 16-unit box.
  const compileRenditions = (dir: string, renditions: Record<string, Rendition>) =>
    Object.fromEntries(
      Object.entries(renditions)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([profile, r]) => {
          if (r.kind !== "authored") return [profile, { kind: "provider" as const, provider: r.provider, name: r.name }];
          const svg = readFileSync(join(dir, r.source), "utf8").trim();
          const viewBox = svg.match(/viewBox="([^"]+)"/)?.[1] ?? "0 0 16 16";
          return [profile, { kind: "authored" as const, svg, viewBox }];
        }),
    );

  const catalog = admitted.map(({ mark, dir }) => ({
    id: mark.id,
    namespace: mark.namespace,
    meaning: mark.meaning,
    ...(mark.mnemonic ? { mnemonic: mark.mnemonic } : {}),
    ...(mark.drawnFor?.length ? { drawnFor: mark.drawnFor } : {}),
    colorOwner: mark.colorOwner,
    renditions: compileRenditions(dir, mark.renditions),
    ...(mark.variants
      ? {
          variants: Object.fromEntries(
            Object.entries(mark.variants)
              .sort(([a], [b]) => a.localeCompare(b))
              .map(([variant, renditions]) => [variant, compileRenditions(dir, renditions)]),
          ),
        }
      : {}),
  }));

  const banner = (hash: string) => `// Generated by scripts/semantic-marks/compile.ts from design/icon-system.
// Do not edit. Run \`bun run marks:write\` after changing the source graph;
// \`bun run marks:check\` fails if this file has drifted from it.
// graph ${hash}
`;

  const ts = `${banner("__HASH__")}
/** One mark's drawing at one Render Profile. */
export type SemanticMarkRendition =
  | { readonly kind: "authored"; readonly svg: string; readonly viewBox: string }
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
  /** Every source identity this one drawing serves. Shared under ADR-0103 and ADR-0104. */
  readonly drawnFor?: readonly string[];
  readonly colorOwner: string | null;
  readonly renditions: Readonly<Record<string, SemanticMarkRendition>>;
  /** Named states of this one mark, each total over the same profiles. The default state is \`renditions\`. */
  readonly variants?: Readonly<Record<string, Readonly<Record<string, SemanticMarkRendition>>>>;
}

export const SEMANTIC_MARKS: readonly SemanticMark[] = ${JSON.stringify(catalog, null, 2)};

export const SEMANTIC_MARK_BY_ID: Readonly<Record<string, SemanticMark>> =
  Object.fromEntries(SEMANTIC_MARKS.map((m) => [m.id, m]));

/** Target kind to mark id, as the Format Adapter resolves it. */
export const TARGET_MARK_BY_KIND: Readonly<Record<string, string>> = ${JSON.stringify(bindings.target.bindings, null, 2)};

/**
 * The Shell's icon names to mark ids (ADR-0032's vocabulary under ADR-0105).
 * \`as const\`, because \`WorkbenchIconName\` is derived from these keys: a name
 * exists exactly when the registry binds it.
 */
export const WORKBENCH_ICON_BINDINGS = ${JSON.stringify(bindings.workbench.bindings, null, 2)} as const;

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
          variants: admitted
            .filter(({ mark }) => mark.namespace === id)
            .reduce((n, { mark }) => n + Object.keys(mark.variants ?? {}).length, 0),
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
     * A rule here would contradict an accepted decision. ADR-0100 makes the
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
        Object.entries(c.byTone).map(([tone, value]) => [tone, { value, ratio: c.ratios[tone] }]),
      ),
    })),
  };

  const specimens = buildSpecimenCatalog({
    surfaces: registry.surfaces,
    ink: registry.specimen.ink,
    contrastFloor: registry.contrastFloor,
    namespaces: Object.fromEntries(
      Object.entries(registry.namespaces)
        .filter(([, ns]) => ns.admitted)
        .map(([id, ns]) => [id, { renderProfiles: ns.renderProfiles, colorOwner: ns.colorOwner, note: ns.note }]),
    ),
    marks: catalog,
    colours,
    structureBindings: bindings.structure.bindings,
    storageBindings: bindings.storage.bindings,
    counts: {
      marks: admitted.length,
      renditions: admitted.reduce(
        (n, { mark }) =>
          n + registry.namespaces[mark.namespace].renderProfiles.length * (1 + Object.keys(mark.variants ?? {}).length),
        0,
      ),
    },
  });

  const hash = createHash("sha256")
    .update(JSON.stringify({
      catalog,
      colours,
      bindings: bindings.structure.bindings,
      target: bindings.target.bindings,
      storage: bindings.storage.bindings,
      workbench: bindings.workbench.bindings,
      specimen: registry.specimen,
    }))
    .digest("hex")
    .slice(0, 16);

  return {
    hash,
    outputs: [
      { path: OUT_TS, body: ts.replaceAll("__HASH__", hash) },
      { path: OUT_CSS, body: css.replaceAll("__HASH__", hash) },
      { path: OUT_AUDIT, body: `${JSON.stringify({ graph: hash, ...audit }, null, 2)}\n` },
      { path: OUT_SPECIMENS, body: specimens.replaceAll("__HASH__", hash) },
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
