import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import {
  SEMANTIC_MARKS,
  SEMANTIC_MARK_BY_ID,
  STORAGE_MARK_BINDINGS,
  STRUCTURE_MARK_BINDINGS,
  TARGET_MARK_BY_KIND,
  WORKBENCH_ICON_BINDINGS,
} from "../src/generated/semanticMarks";

/**
 * The registry's contract, checked from outside the compiler.
 *
 * ADR-0098 asks for generated text outputs that are "tracked but mechanically
 * regenerated and drift-checked". Tracking them without a check is the worse of
 * the two states: the file looks authoritative and can be edited by hand, and
 * nothing notices until a consumer reads a mark the source graph no longer
 * describes. So the first test runs the compiler's own `check` and fails if the
 * committed output no longer matches the graph.
 *
 * The rest assert the properties a consumer is allowed to rely on, from the
 * generated module rather than from the compiler's internals — a compiler that
 * validates its own output proves less than one whose output is validated by
 * something that did not build it.
 */
describe("semantic mark registry", () => {
  test("generated output has not drifted from design/icon-system", () => {
    const run = spawnSync("bun", ["run", "scripts/semantic-marks/compile.ts", "check"], { encoding: "utf8" });
    const output = `${run.stdout ?? ""}${run.stderr ?? ""}`;
    expect(output).not.toContain("drifted");
    expect(run.status).toBe(0);
  });

  test("every mark's renditions, and every variant's, cover its namespace's legal profiles", () => {
    const registry = JSON.parse(readFileSync("design/icon-system/registry.json", "utf8"));
    for (const mark of SEMANTIC_MARKS) {
      const profiles = [...(registry.namespaces[mark.namespace].renderProfiles as string[])].sort();
      expect(Object.keys(mark.renditions).sort()).toEqual(profiles);
      // A variant is the same mark in another state, held to the same rule:
      // a state with no drawing at some profile would silently show the
      // default state instead.
      for (const renditions of Object.values(mark.variants ?? {})) {
        expect(Object.keys(renditions).sort()).toEqual(profiles);
      }
    }
  });

  test("a rendition is either an authored drawing or a named provider, never absent", () => {
    const codicons = new Set(
      [...readFileSync("node_modules/@vscode/codicons/dist/codicon.css", "utf8").matchAll(/\.codicon-([a-z0-9-]+):before/g)]
        .map((m) => m[1]),
    );
    for (const mark of SEMANTIC_MARKS) {
      const all = [mark.renditions, ...Object.values(mark.variants ?? {})].flatMap((r) => Object.values(r));
      for (const rendition of all) {
        if (rendition.kind === "authored") {
          expect(rendition.svg).toMatch(/^<svg[^>]*viewBox="/);
          expect(rendition.svg).toContain(`viewBox="${rendition.viewBox}"`);
          expect(rendition.svg).not.toMatch(/<script|<foreignObject|\son[a-z]+\s*=/i);
        } else {
          // The only provider is the pinned Codicons, and it has to ship the glyph.
          expect(rendition.provider).toBe("codicon");
          expect(codicons.has(rendition.name)).toBe(true);
        }
      }
    }
  });

  test("the Shell's icon names are registry bindings, and the registry-backed ones stayed put", () => {
    // ADR-0105: `WorkbenchIconName` is derived from this table, so a name
    // exists exactly when it is bound, and every binding has to resolve to a
    // mark with a `standard` rendition the adapter can draw.
    const names = Object.keys(WORKBENCH_ICON_BINDINGS);
    expect(names.length).toBeGreaterThanOrEqual(84);
    for (const name of names) {
      const mark = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name as keyof typeof WORKBENCH_ICON_BINDINGS]];
      expect(mark).toBeDefined();
      expect(mark.renditions.standard).toBeDefined();
    }
    expect(WORKBENCH_ICON_BINDINGS.parquet).toBe("target.apache-parquet");
    expect(WORKBENCH_ICON_BINDINGS.rowGroup).toBe("structure.row-group");
    expect(WORKBENCH_ICON_BINDINGS.streamBloomFilterUtf8).toBe("structure.stream-bloom-filter-utf8");
    expect(WORKBENCH_ICON_BINDINGS.close).toBe("workbench.close");
    // The Workbench namespace spends no colour: a companion takes the surface's.
    for (const mark of SEMANTIC_MARKS.filter((m) => m.namespace === "workbench")) {
      expect(mark.colorOwner).toBeNull();
    }
    for (const name of ["fieldRequired", "fieldOptional", "fieldRepeated"] as const) {
      expect(SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]].colorOwner).toBeNull();
    }
    expect(SEMANTIC_MARKS.filter((m) => m.namespace === "workbench").length).toBe(70);
  });

  test("ids are unique and every binding resolves to one", () => {
    expect(new Set(SEMANTIC_MARKS.map((m) => m.id)).size).toBe(SEMANTIC_MARKS.length);
    for (const id of Object.values(TARGET_MARK_BY_KIND)) expect(SEMANTIC_MARK_BY_ID[id]).toBeDefined();
    for (const b of STRUCTURE_MARK_BINDINGS) expect(SEMANTIC_MARK_BY_ID[b.mark]).toBeDefined();
  });

  test("no format draws two of its own node kinds with one mark", () => {
    // ADR-0103 lets formats share a silhouette because their nodes are never
    // siblings. Two kinds of one format are, so this is the constraint that
    // replaced one-drawing-per-node rather than a nicety on top of it.
    const perFormat = new Map<string, Map<string, string>>();
    for (const b of STRUCTURE_MARK_BINDINGS) {
      const inFormat = perFormat.get(b.format) ?? new Map<string, string>();
      expect(inFormat.get(b.mark)).toBeUndefined();
      inFormat.set(b.mark, b.nativeKind);
      perFormat.set(b.format, inFormat);
    }
  });

  test("sharing across formats is real, not an unexercised allowance", () => {
    const formats = new Map<string, Set<string>>();
    for (const b of STRUCTURE_MARK_BINDINGS) {
      formats.set(b.mark, (formats.get(b.mark) ?? new Set()).add(b.format));
    }
    const shared = [...formats.values()].filter((f) => f.size > 1);
    expect(shared.length).toBeGreaterThan(0);
  });

  test("each namespace owns colour the way its budget says", () => {
    // ADR-0107 gives the seven typed Data Type families their own colours;
    // encoding and codec still share their respective namespace colours.
    const storageGroups = new Set<string>();
    for (const mark of SEMANTIC_MARKS) {
      if (mark.namespace === "structure") expect(mark.colorOwner).toBeNull();
      if (mark.namespace === "target") expect(mark.colorOwner).toBe(mark.id);
      if (mark.namespace === "storage") {
        expect(mark.colorOwner).toBe(mark.id.startsWith("storage.data-type.")
          ? mark.id
          : mark.id.split(".").slice(0, 2).join("."));
        storageGroups.add(mark.colorOwner!);
      }
    }
    expect(storageGroups.size).toBe(9);
  });

  test("every colour a mark claims has a token in the generated stylesheet", () => {
    const css = readFileSync("src/generated/semanticMarks.css", "utf8");
    const owners = new Set(SEMANTIC_MARKS.map((m) => m.colorOwner).filter((o): o is string => o !== null));
    expect(owners.size).toBeGreaterThan(0);
    for (const owner of owners) expect(css).toContain(`--mark-${owner.replace(/\./g, "-")}:`);
  });

  test("storage collapses codecs without merging their identities", () => {
    // ADR-0104 draws fourteen source codecs with five marks. Asserted against
    // the bindings rather than against `drawnFor` alone: the first version of
    // this read a field the compiler was not emitting, so it compared an empty
    // array with itself and would have passed however the codecs were bound.
    const codecs = SEMANTIC_MARKS.filter((m) => m.id.startsWith("storage.compression-codec."));
    expect(codecs).toHaveLength(5);

    const bound = STORAGE_MARK_BINDINGS.filter((b) => b.namespace === "compression-codec");
    expect(bound).toHaveLength(14);
    expect(new Set(bound.map((b) => b.sourceIdentity)).size).toBe(14);
    expect(new Set(bound.map((b) => b.mark)).size).toBe(5);
    for (const b of bound) expect(SEMANTIC_MARK_BY_ID[b.mark]).toBeDefined();

    // The catalog says the same thing, so a consumer reading only the generated
    // module can see which identities share a drawing.
    const drawn = codecs.flatMap((m) => m.drawnFor ?? []);
    expect(drawn).toHaveLength(14);
    expect(new Set(drawn).size).toBe(14);
  });

  test("every storage identity resolves, and none is bound twice", () => {
    expect(STORAGE_MARK_BINDINGS.length).toBeGreaterThan(0);
    const seen = new Set<string>();
    for (const b of STORAGE_MARK_BINDINGS) {
      const key = `${b.namespace}.${b.sourceIdentity}`;
      expect(seen.has(key)).toBe(false);
      seen.add(key);
      expect(SEMANTIC_MARK_BY_ID[b.mark]).toBeDefined();
    }
  });

  test("the specimen catalog draws every rendition from the same catalog, and nothing else", () => {
    // ADR-0098 names specimens as a compiler target. The sheet is generated
    // from the catalog the product reads, so a reviewer signs off on what
    // ships rather than on the prototypes' sketches — and it is one inert file:
    // no script, no font, no reference to anything outside itself.
    const html = readFileSync("design/icon-system/specimens.html", "utf8");
    expect(html).not.toMatch(/<script|<link|<iframe|\bsrc=|url\(|@import/i);
    expect(html).toContain(`graph ${JSON.parse(readFileSync("design/icon-system/audit.json", "utf8")).graph}`);

    const registry = JSON.parse(readFileSync("design/icon-system/registry.json", "utf8"));
    const surfaces = Object.keys(registry.surfaces).length;
    let expected = 0;
    for (const mark of SEMANTIC_MARKS) {
      expect(html).toContain(`<code>${mark.id}</code>`);
      for (const renditions of [mark.renditions, ...Object.values(mark.variants ?? {})]) {
        for (const [profile, rendition] of Object.entries(renditions)) {
          if (rendition.kind !== "authored") continue;
          // `standard` is one drawing declared for 16px and above, so the sheet
          // shows it twice; every other profile is authored for one size.
          expected += surfaces * (profile === "standard" ? 2 : 1);
        }
      }
    }
    expect((html.match(/<svg\b/g) ?? []).length).toBe(expected);

    // A colourless namespace is drawn in the registry's specimen ink, which is
    // held to the same floor as a token, and a coloured one in its own token.
    for (const [tone, ink] of Object.entries(registry.specimen.ink as Record<string, string>)) {
      expect(html).toContain(`style="color:${ink}"`);
      expect(registry.surfaces[tone]).toBeDefined();
    }
    expect(html).toContain("--mark-target-apache-parquet");
    expect(html).toContain("--mark-storage-data-type");
  });

  test("compiling twice produces the same bytes", () => {
    const outputs = [
      "src/generated/semanticMarks.ts",
      "src/generated/semanticMarks.css",
      "design/icon-system/audit.json",
      "design/icon-system/specimens.html",
    ];
    const before = outputs.map((path) => readFileSync(path, "utf8"));
    const run = spawnSync("bun", ["run", "scripts/semantic-marks/compile.ts", "write"], { encoding: "utf8" });
    expect(run.status).toBe(0);
    expect(outputs.map((path) => readFileSync(path, "utf8"))).toEqual(before);
  });
});
