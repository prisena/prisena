import { expect, test } from "bun:test";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

test("documentation checks HTML links and keeps local targets inside the repository", () => {
  const stage = mkdtempSync(join(tmpdir(), "prisena-doc-check-"));
  const root = join(stage, "repository");
  const outside = join(stage, "host-only.md");
  const write = (name: string, text: string) => {
    const path = join(root, name);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  };
  const check = () => spawnSync(process.execPath, ["run", "scripts/check-docs.ts"], { cwd: root, encoding: "utf8" });

  try {
    write("docs/PLUGINS.md", "# Plugins\n\n<a name=\"legacy\"></a>\n");
    write("docs/ARCHITECTURE.md", "# Architecture\n");
    write("README.md", "# Readme\n\n[Legacy anchor](docs/PLUGINS.md#legacy)\n");
    mkdirSync(join(root, "scripts"));
    copyFileSync(resolve(import.meta.dir, "../scripts/check-docs.ts"), join(root, "scripts/check-docs.ts"));
    const init = spawnSync("git", ["init", "--quiet"], { cwd: root, encoding: "utf8" });
    expect(init.status, init.stderr).toBe(0);
    const valid = check();
    expect(valid.status, valid.stderr).toBe(0);

    writeFileSync(outside, "# Host-only document\n");
    symlinkSync(outside, join(root, "alias.md"));
    write("crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md", "<a href=\"absent.md\">An invalid inline link</a>\n");
    write("README.md", `# Readme\n\n[External relative path](../host-only.md)\n\n[Absolute path](${outside})\n\n[External symlink](alias.md)\n`);
    const invalid = check();
    expect(invalid.status).toBe(1);
    expect(invalid.stderr).toContain("crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md links to missing path absent.md");
    for (const link of ["../host-only.md", outside, "alias.md"]) {
      expect(invalid.stderr).toContain(`README.md links outside the repository ${link}`);
    }
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
});
