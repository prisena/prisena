import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseScaffoldArguments, renderScaffold } from "../scripts/plugin-new";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const LICENSE = "Apache-2.0";
const REPOSITORY = "https://github.com/prisena/prisena";

type Table = Record<string, unknown>;

interface DistributionFields {
  readonly license: unknown;
  readonly repository: unknown;
  readonly publish: unknown;
}

function packageTable(source: string, label: string): Table {
  const table = (Bun.TOML.parse(source) as Table).package;
  if (typeof table !== "object" || table === null) throw new Error(`${label} has no [package] table`);
  return table as Table;
}

function distributionFields(table: Table): DistributionFields {
  return { license: table.license, repository: table.repository, publish: table.publish };
}

/** Each workspace member's manifest, from the root member list and its globs. */
function memberManifests(): string[] {
  const root = Bun.TOML.parse(readFileSync(join(ROOT, "Cargo.toml"), "utf8")) as { workspace: { members: string[] } };
  return root.workspace.members.flatMap((member) => member.includes("*")
    ? [...new Bun.Glob(`${member}/Cargo.toml`).scanSync({ cwd: ROOT })].sort()
    : [`${member}/Cargo.toml`]);
}

test("every workspace package declares the project license and is never published", () => {
  const manifests = memberManifests();
  expect(manifests).toContain("src-tauri/Cargo.toml");
  expect(manifests).toContain("plugins/formats/parquet/native/Cargo.toml");
  for (const path of manifests) {
    const table = packageTable(readFileSync(join(ROOT, path), "utf8"), path);
    expect({ path, ...distributionFields(table) })
      .toEqual({ path, license: LICENSE, repository: REPOSITORY, publish: false });
  }
});

test("a scaffolded plugin crate declares the same license", () => {
  const scaffold = renderScaffold(parseScaffoldArguments(["demo-format"]), []);
  const path = `${scaffold.plugin}/native/Cargo.toml`;
  const source = scaffold.files.get(path);
  if (source === undefined) throw new Error(`the scaffold writes no ${path}`);
  expect(distributionFields(packageTable(source, path)))
    .toEqual({ license: LICENSE, repository: REPOSITORY, publish: false });
});
