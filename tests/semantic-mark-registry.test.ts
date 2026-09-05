import { describe, expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { SEMANTIC_MARKS, SEMANTIC_MARK_BY_ID, STORAGE_MARK_BINDINGS, STRUCTURE_MARK_BINDINGS, TARGET_MARK_BY_KIND } from "../src/generated/semanticMarks";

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

  test("every mark's renditions cover its namespace's legal profiles", () => {
    const registry = JSON.parse(readFileSync("design/icon-system/registry.json", "utf8"));
    for (const mark of SEMANTIC_MARKS) {
      const profiles: string[] = registry.namespaces[mark.namespace].renderProfiles;
      expect(Object.keys(mark.renditions).sort()).toEqual([...profiles].sort());
    }
  });

  test("a rendition is either an authored drawing or a named provider, never absent", () => {
    for (const mark of SEMANTIC_MARKS) {
      for (const rendition of Object.values(mark.renditions)) {
        if (rendition.kind === "authored") {
          expect(rendition.svg).toMatch(/^<svg[^>]*viewBox="/);
          expect(rendition.svg).not.toMatch(/<script|<foreignObject|\son[a-z]+\s*=/i);
        } else {
          expect(rendition.provider.length).toBeGreaterThan(0);
          expect(rendition.name.length).toBeGreaterThan(0);
        }
      }
    }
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
    // ADR-0099 and ADR-0104: identity owns one colour per mark, structure owns
    // none, and storage owns one per sub-namespace shared by every mark in it.
    const storageGroups = new Set<string>();
    for (const mark of SEMANTIC_MARKS) {
      if (mark.namespace === "structure") expect(mark.colorOwner).toBeNull();
      if (mark.namespace === "target") expect(mark.colorOwner).toBe(mark.id);
      if (mark.namespace === "storage") {
        expect(mark.colorOwner).toMatch(/^storage\.[a-z-]+$/);
        storageGroups.add(mark.colorOwner!);
      }
    }
    // Twenty marks sharing three tokens is the whole point of the decision; if
    // this ever equalled the mark count the budget would have quietly reverted.
    expect(storageGroups.size).toBe(3);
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

  test("compiling twice produces the same bytes", () => {
    const before = readFileSync("src/generated/semanticMarks.ts", "utf8");
    const run = spawnSync("bun", ["run", "scripts/semantic-marks/compile.ts", "write"], { encoding: "utf8" });
    expect(run.status).toBe(0);
    expect(readFileSync("src/generated/semanticMarks.ts", "utf8")).toBe(before);
  });
});
