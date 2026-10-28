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
    expect(names.length).toBeGreaterThanOrEqual(69);
    for (const name of names) {
      const mark = SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name as keyof typeof WORKBENCH_ICON_BINDINGS]];
      expect(mark).toBeDefined();
      expect(mark.renditions.standard).toBeDefined();
    }
    expect(WORKBENCH_ICON_BINDINGS.parquet).toBe("target.apache-parquet");
    expect(WORKBENCH_ICON_BINDINGS.csvFile).toBe("target.csv-file");
    expect(WORKBENCH_ICON_BINDINGS.columnChunk).toBe("structure.column-chunk");
    expect(WORKBENCH_ICON_BINDINGS.dataFile).toBe("structure.data-file");
    expect(WORKBENCH_ICON_BINDINGS.rowGroup).toBe("structure.row-group");
    expect(WORKBENCH_ICON_BINDINGS.pageDictionary).toBe("structure.dictionary-page");
    expect(WORKBENCH_ICON_BINDINGS.close).toBe("workbench.close");
    // The Workbench namespace spends no colour: a companion takes the surface's.
    for (const mark of SEMANTIC_MARKS.filter((m) => m.namespace === "workbench")) {
      expect(mark.colorOwner).toBeNull();
    }
    for (const name of ["fieldRequired", "fieldOptional", "fieldRepeated"] as const) {
      expect(SEMANTIC_MARK_BY_ID[WORKBENCH_ICON_BINDINGS[name]].colorOwner).toBeNull();
    }
    expect(SEMANTIC_MARKS.filter((m) => m.namespace === "workbench").length).toBe(78);
    expect(WORKBENCH_ICON_BINDINGS.pin).toBe("workbench.pin");
    expect(SEMANTIC_MARK_BY_ID["workbench.pin"].renditions.standard).toMatchObject({ provider: "codicon", name: "pinned" });
    // Cancel stops a Run: the stop square that answers Run's triangle, never
    // Close, which an icon-only Cancel in a narrow editor would read as.
    expect(WORKBENCH_ICON_BINDINGS.stop).toBe("workbench.stop");
    expect(SEMANTIC_MARK_BY_ID["workbench.stop"].renditions.standard).toMatchObject({ provider: "codicon", name: "debug-stop" });
    // A Page's bytes and the parts of them (ADR-0178): the byte grid the
    // Stored payload route drew, and one mark per part no other mark means.
    expect(WORKBENCH_ICON_BINDINGS.bytes).toBe("structure.stored-payload");
    expect(SEMANTIC_MARK_BY_ID["workbench.byte-header"].renditions.standard).toMatchObject({ provider: "codicon", name: "bracket" });
    expect(SEMANTIC_MARK_BY_ID["workbench.byte-values"].renditions.standard).toMatchObject({ provider: "codicon", name: "symbol-variable" });
    expect(SEMANTIC_MARK_BY_ID["workbench.byte-dictionary"].renditions.standard).toMatchObject({ provider: "codicon", name: "symbol-enum" });
    expect(WORKBENCH_ICON_BINDINGS.arrowRight).toBe("workbench.arrow-right");
    expect(WORKBENCH_ICON_BINDINGS.arrowRight).not.toBe(WORKBENCH_ICON_BINDINGS.arrow);
    // The Properties Tool has its own mark (ADR-0158) rather than the data
    // file's, because the subject it states is not always a file.
    expect(WORKBENCH_ICON_BINDINGS.properties).toBe("workbench.properties");
    expect(SEMANTIC_MARK_BY_ID["workbench.properties"].renditions.standard).toMatchObject({ provider: "codicon", name: "info" });
    // A Run page's Profile view has its own mark (ADR-0182): its Results
    // keep the results mark and its Plan the plan mark.
    expect(WORKBENCH_ICON_BINDINGS.profile).toBe("workbench.profile");
    expect(SEMANTIC_MARK_BY_ID["workbench.profile"].renditions.standard).toMatchObject({ provider: "codicon", name: "pulse" });
    expect(new Set([WORKBENCH_ICON_BINDINGS.results, WORKBENCH_ICON_BINDINGS.plan, WORKBENCH_ICON_BINDINGS.profile]).size).toBe(3);
  });

  test("every mark is reachable through a binding or the hand-drawn module", () => {
    // A mark no name, kind or source identity binds, and that `Glyphs.tsx`
    // does not draw by id, is a mark nobody can ask for — so it may not stay.
    const glyphs = readFileSync("src/components/primitives/Glyphs.tsx", "utf8");
    const reachable = new Set<string>([
      ...Object.values(WORKBENCH_ICON_BINDINGS),
      ...Object.values(TARGET_MARK_BY_KIND),
      ...STRUCTURE_MARK_BINDINGS.map((b) => b.mark),
      ...STORAGE_MARK_BINDINGS.map((b) => b.mark),
      ...[...glyphs.matchAll(/id="(workbench\.[a-z0-9-]+)"/g)].map((m) => m[1]),
    ]);
    expect(SEMANTIC_MARKS.map((m) => m.id).filter((id) => !reachable.has(id))).toEqual([]);
  });

  test("a tombstoned id stays out of the catalog, and the reversed removal stays reversed", () => {
    const retired: string[] = JSON.parse(readFileSync("design/icon-system/tombstones.json", "utf8")).retired;
    for (const id of retired) expect(SEMANTIC_MARK_BY_ID[id]).toBeUndefined();
    // ADR-0155's phase P8 tombstoned these 33 by mistake on 2026-09-28 and
    // they were restored the same day with identical meaning: the Inspection
    // Document draws them again (docs/SEMANTIC_MARK_SYSTEM.md).
    const restored = [
      ...["block-sort", "lz-entropy", "lz77", "other", "uncompressed"].map((slug) => `storage.compression-codec.${slug}`),
      ...["binary", "boolean", "nested", "number", "other", "temporal", "text"].map((slug) => `storage.data-type.${slug}`),
      ...["bit-packed", "byte-stream-split", "delta", "dictionary", "direct", "other", "plain", "rle"]
        .map((slug) => `storage.value-encoding.${slug}`),
      ...["data-page-v1", "data-page-v2", "dictionary-page", "page-index", "row-group", "stored-payload", "symbol-field", "unknown-page"]
        .map((slug) => `structure.${slug}`),
      ...["columns", "field-optional", "field-repeated", "field-required", "page-data"].map((slug) => `workbench.${slug}`),
    ];
    expect(new Set(restored).size).toBe(33);
    for (const id of restored) {
      expect(retired).not.toContain(id);
      expect(SEMANTIC_MARK_BY_ID[id]).toBeDefined();
    }
  });

  test("ids are unique and every binding resolves to one", () => {
    expect(new Set(SEMANTIC_MARKS.map((m) => m.id)).size).toBe(SEMANTIC_MARKS.length);
    for (const id of Object.values(TARGET_MARK_BY_KIND)) expect(SEMANTIC_MARK_BY_ID[id]).toBeDefined();
    for (const b of STRUCTURE_MARK_BINDINGS) expect(SEMANTIC_MARK_BY_ID[b.mark]).toBeDefined();
  });

  test("a structure mark claims only the native kinds the bindings send to it", () => {
    // `drawnFor` and `bindings/structure.json` state one fact twice, and the
    // compiler's `drawn-for-agrees` refuses a contradiction; this reads the
    // same agreement from the generated catalog. `structure.data-file` is
    // asked for by name alone (`dataFile`), so it claims no kind.
    const structure = SEMANTIC_MARKS.filter((m) => m.namespace === "structure");
    expect(structure).toHaveLength(23);
    for (const mark of structure) {
      for (const identity of mark.drawnFor ?? []) {
        expect(STRUCTURE_MARK_BINDINGS.filter((b) => b.nativeKind === identity).map((b) => b.mark)).toContain(mark.id);
      }
    }
    expect(SEMANTIC_MARK_BY_ID["structure.data-file"]?.drawnFor ?? []).toEqual([]);
  });

  test("the table formats bind fresh targets and shared concept glyphs without reviving retired identities", () => {
    // Plan D5/D6: each table target is a fresh pictorial id, and each table
    // concept one structure glyph whichever format draws it (ADR-0103).
    const targets = { deltaTable: "target.delta-table", paimonTable: "target.paimon-table", hudiTable: "target.hudi-table", icebergTable: "target.iceberg-table" } as const;
    for (const [name, id] of Object.entries(targets)) {
      expect(TARGET_MARK_BY_KIND[id]).toBe(id);
      expect(WORKBENCH_ICON_BINDINGS[name as keyof typeof WORKBENCH_ICON_BINDINGS]).toBe(id);
      expect(SEMANTIC_MARK_BY_ID[id].colorOwner).toBe(id);
      expect(SEMANTIC_MARK_BY_ID[id].mnemonic).toBeUndefined();
    }
    const concepts = {
      tableCommit: "structure.table-commit", tableHistory: "structure.table-history", manifestList: "structure.manifest-listing",
      manifest: "structure.table-manifest", tableDataFile: "structure.table-data-file", partition: "structure.table-partition",
      fileGroup: "structure.file-id-group", fileSlice: "structure.base-log-slice", logBlock: "structure.record-block",
      deletionVector: "structure.row-deletion-bitmap", tombstone: "structure.file-tombstone", changelog: "structure.change-feed",
    } as const;
    for (const [name, id] of Object.entries(concepts)) {
      expect(WORKBENCH_ICON_BINDINGS[name as keyof typeof WORKBENCH_ICON_BINDINGS]).toBe(id);
      expect(SEMANTIC_MARK_BY_ID[id].colorOwner).toBeNull();
    }
    // The table data file is not the Shell's generic data file, whose level a
    // table plugin's slot would otherwise retint (plan D4).
    expect(WORKBENCH_ICON_BINDINGS.tableDataFile).not.toBe(WORKBENCH_ICON_BINDINGS.dataFile);
    // Every format that has a concept draws it with the same mark.
    for (const kind of ["delta.Version", "paimon.Snapshot", "iceberg.Snapshot", "hudi.Instant"]) {
      expect(STRUCTURE_MARK_BINDINGS.find((b) => b.nativeKind === kind)?.mark).toBe("structure.table-commit");
    }
    expect(STRUCTURE_MARK_BINDINGS.find((b) => b.nativeKind === "hudi.LogBlock")?.mark).toBe("structure.record-block");
    for (const id of [
      "target.apache-hudi", "target.apache-iceberg", "target.apache-paimon", "target.delta-lake",
      "structure.history", "structure.manifest-list", "structure.partition", "structure.file-group", "structure.file-slice",
      "structure.log-block", "structure.deletion-vector", "structure.tombstone", "structure.changelog-entry",
    ]) {
      expect(SEMANTIC_MARK_BY_ID[id]).toBeUndefined();
    }
  });

  test("Avro OCF binds fresh target, Header and Data Block marks without reviving retired identities", () => {
    expect(TARGET_MARK_BY_KIND["target.avro-file"]).toBe("target.avro-file");
    expect(WORKBENCH_ICON_BINDINGS.avroFile).toBe("target.avro-file");
    expect(WORKBENCH_ICON_BINDINGS.avroHeader).toBe("structure.ocf-header");
    expect(WORKBENCH_ICON_BINDINGS.avroBlock).toBe("structure.record-block");
    expect(STRUCTURE_MARK_BINDINGS.filter((binding) => binding.format === "avro"))
      .toEqual([
        { format: "avro", nativeKind: "avro.Header", role: "metadata-inventory", mark: "structure.ocf-header" },
        { format: "avro", nativeKind: "avro.DataBlock", role: "physical-group", mark: "structure.record-block" },
      ]);
    expect(SEMANTIC_MARK_BY_ID["target.avro-file"].colorOwner).toBe("target.avro-file");
    for (const id of ["structure.ocf-header", "structure.record-block"]) {
      expect(SEMANTIC_MARK_BY_ID[id].colorOwner).toBeNull();
    }
    for (const id of ["target.apache-avro", "structure.avro-header", "structure.avro-block"]) {
      expect(SEMANTIC_MARK_BY_ID[id]).toBeUndefined();
    }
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

  test("each namespace owns colour the way its budget says", () => {
    // ADR-0107 gives the seven typed Data Type families their own colours;
    // encoding and codec still share their respective namespace colours. A
    // storage mark may claim only a group the registry declares.
    const registry = JSON.parse(readFileSync("design/icon-system/registry.json", "utf8"));
    const declared = Object.keys(registry.namespaces.storage.colours ?? {});
    const storageGroups = new Set<string>();
    for (const mark of SEMANTIC_MARKS) {
      if (mark.namespace === "structure") expect(mark.colorOwner).toBeNull();
      if (mark.namespace === "target") expect(mark.colorOwner).toBe(mark.id);
      if (mark.namespace === "storage") {
        expect(mark.colorOwner).toBe(mark.id.startsWith("storage.data-type.")
          ? mark.id
          : mark.id.split(".").slice(0, 2).join("."));
        expect(declared).toContain(mark.colorOwner ?? "");
        storageGroups.add(mark.colorOwner!);
      }
    }
    expect(registry.namespaces.storage.colorOwner).toBe("per-namespace");
    expect(storageGroups.size).toBe(9);
    expect(declared.sort()).toEqual([...storageGroups].sort());
  });

  test("the stylesheet holds a token for every colour a mark claims, and no other", () => {
    // A token no mark claims is a colour nobody draws.
    const css = readFileSync("src/generated/semanticMarks.css", "utf8");
    const owners = new Set(SEMANTIC_MARKS.map((m) => m.colorOwner).filter((o): o is string => o !== null));
    expect(owners.size).toBeGreaterThan(0);
    const expected = [...owners].map((owner) => `--mark-${owner.replace(/\./g, "-")}`).sort();
    for (const block of css.match(/\{[^}]*\}/g) ?? []) {
      expect([...block.matchAll(/(--mark-[a-z0-9-]+):/g)].map((m) => m[1]).sort()).toEqual(expected);
    }
    expect(css).toContain("--mark-storage-data-type-number:");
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
    const registry = JSON.parse(readFileSync("design/icon-system/registry.json", "utf8"));
    expect(registry.namespaces.storage.renderProfiles).toEqual(["compact-12", "compact-16", "presentation-24", "presentation-32"]);
    expect(STORAGE_MARK_BINDINGS.length).toBeGreaterThan(0);
    expect(SEMANTIC_MARKS.filter((m) => m.namespace === "storage")).toHaveLength(20);
    // Several identities may share a drawing under ADR-0104, but one identity
    // is bound once and to a mark that exists.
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
    // from the catalog the product reads, so a reviewer signs off on the
    // product's renditions. It is one inert file:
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
    expect(html).toContain("--mark-target-csv-file");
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
