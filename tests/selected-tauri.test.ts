import { expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const launcher = fileURLToPath(new URL("../scripts/selected-tauri.ts", import.meta.url));
const root = fileURLToPath(new URL("..", import.meta.url));

test.each(["dev", "build"])("the %s command derives Host features and macOS association from the build selection", (command) => {
  const directory = mkdtempSync(join(tmpdir(), "prisena-tauri-feature-"));
  try {
    writeFileSync(join(directory, "bun"), "#!/bin/sh\nprintf '%s\\n' \"$@\"\n", { mode: 0o755 });
    const selection = {
      schemaVersion: "prisena-build-selection-v2",
      formats: [],
      query: false,
      generate: [],
    };
    const csvOnly = join(directory, "csv-only.json");
    writeFileSync(csvOnly, JSON.stringify({ ...selection, plugins: ["csv"] }));
    const peerOnly = join(directory, "parquet-peer-only.json");
    writeFileSync(peerOnly, JSON.stringify({ ...selection, plugins: ["parquet-peer"] }));
    const bothAliases = join(directory, "both-aliases");
    const oneAlias = join(directory, "one-alias");
    const parquetManifest = JSON.parse(readFileSync(join(root, "plugins/formats/parquet/plugin.json"), "utf8")) as {
      recognition: Record<string, unknown>;
    };
    for (const [fixture, extensions] of [[bothAliases, [".parquet", ".pq"]], [oneAlias, [".parquet"]]] as const) {
      const plugin = join(fixture, "plugins/formats/parquet-peer");
      mkdirSync(plugin, { recursive: true });
      writeFileSync(join(plugin, "plugin.json"), JSON.stringify({
        ...parquetManifest,
        id: "parquet-peer",
        recognition: { ...parquetManifest.recognition, extensions },
      }));
    }
    for (const [profile, features, registersParquet, cwd = root] of [
      [join(root, "build-configs/default.json"), [], true],
      [join(root, "build-configs/loopback-development.json"), ["--features", "remote-sources,development-loopback"], true],
      [csvOnly, [], false],
      [peerOnly, [], true, bothAliases],
      [peerOnly, [], false, oneAlias],
    ] as const) {
      const result = Bun.spawnSync([process.execPath, "run", launcher, command, "--config", "native config.json"], {
        cwd,
        env: {
          ...process.env,
          PATH: directory + ":" + process.env.PATH,
          PRISENA_BUILD_CONFIG: profile,
        },
      });
      expect(result.exitCode, result.stderr.toString()).toBe(0);
      const association = command === "build" && process.platform === "darwin" && registersParquet
        ? ["--config", '{"bundle":{"macOS":{"infoPlist":"ParquetDocumentTypes.plist"}}}']
        : [];
      expect(result.stdout.toString().trimEnd().split("\n")).toEqual([
        "run", "--bun", "tauri", command, ...features, ...association, "--config", "native config.json",
      ]);
    }
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test.skipIf(process.platform !== "darwin")("the bundled association declares one imported Parquet viewer for both extensions", () => {
  const plist = (name: string): Record<string, unknown> => {
    const result = Bun.spawnSync(["plutil", "-convert", "json", "-o", "-", join(root, "src-tauri", name)]);
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    return JSON.parse(result.stdout.toString());
  };
  const base = plist("Info.plist");
  expect(base).not.toHaveProperty("CFBundleDocumentTypes");
  expect(base).not.toHaveProperty("UTImportedTypeDeclarations");
  const association = plist("ParquetDocumentTypes.plist");
  expect(association).toEqual({
    CFBundleDocumentTypes: [{
      CFBundleTypeName: "Apache Parquet",
      CFBundleTypeRole: "Viewer",
      LSHandlerRank: "Alternate",
      LSItemContentTypes: ["app.prisena.parquet"],
    }],
    UTImportedTypeDeclarations: [{
      UTTypeIdentifier: "app.prisena.parquet",
      UTTypeDescription: "Apache Parquet",
      UTTypeConformsTo: ["public.data", "public.content"],
      UTTypeTagSpecification: {
        "public.filename-extension": ["parquet", "pq"],
        "public.mime-type": "application/vnd.apache.parquet",
      },
    }],
  });
});
