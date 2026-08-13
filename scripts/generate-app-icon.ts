/** Compile the tracked Icon Composer document into ignored bundle resources. */

import { copyFileSync, mkdirSync, rmSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const document = join(root, "src-tauri", "AppIcon.icon");
const output = join(root, "src-tauri", "icons");
const compiled = join(output, "adaptive");

rmSync(compiled, { recursive: true, force: true });
mkdirSync(compiled, { recursive: true });

const result = spawnSync("xcrun", [
  "actool", document, "--compile", compiled, "--platform", "macosx",
  "--minimum-deployment-target", "26.0", "--app-icon", "AppIcon",
  "--output-partial-info-plist", join(compiled, "AppIcon.plist"),
  "--warnings", "--errors", "--notices",
], { cwd: root, stdio: "inherit" });
if (result.error) throw result.error;
if (result.status !== 0) throw new Error(`actool exited with ${result.status}`);

for (const name of ["Assets.car", "AppIcon.icns"]) {
  const source = join(compiled, name);
  if (statSync(source).size === 0) throw new Error(`actool emitted an empty ${name}`);
  copyFileSync(source, join(output, name));
}

console.log("compiled src-tauri/AppIcon.icon for macOS 26+");
