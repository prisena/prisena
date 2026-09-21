/** Compile the tracked Icon Composer document into ignored bundle resources. */

import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync } from "node:fs";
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

// Tauri codegen requires a PNG window icon even on macOS. Derive it from
// the same compiled ICNS used by the Dock, never from a legacy raster asset.
const png = spawnSync("sips", [
  "-s", "format", "png", join(compiled, "AppIcon.icns"),
  "--out", join(compiled, "AppIcon.png"),
], { cwd: root, stdio: "inherit" });
if (png.error) throw png.error;
if (png.status !== 0) throw new Error(`sips exited with ${png.status}`);

const artifacts = ["Assets.car", "AppIcon.icns", "AppIcon.png"];
for (const name of artifacts) {
  if (statSync(join(compiled, name)).size === 0) throw new Error(`empty ${name}`);
}
for (const name of artifacts) {
  const source = join(compiled, name);
  const destination = join(output, name);
  // Preserve identical codegen inputs so a Worker-only edit keeps the host
  // build fresh. Assets.car may change under actool; the host never embeds it.
  if (!existsSync(destination) || !readFileSync(source).equals(readFileSync(destination))) {
    copyFileSync(source, destination);
  }
}

// Retire generated outputs of the old icon pipeline in existing checkouts.
// The editable source lives outside this ignored directory: ../AppIcon.icon.
for (const name of [
  "icon.png", "icon.icns", "icon.ico", "AppIcon.icon",
  "app-icon-default.svg", "app-icon-dark.svg",
  "32x32.png", "64x64.png", "128x128.png", "128x128@2x.png",
  "Square30x30Logo.png", "Square44x44Logo.png", "Square71x71Logo.png",
  "Square89x89Logo.png", "Square107x107Logo.png", "Square142x142Logo.png",
  "Square150x150Logo.png", "Square284x284Logo.png", "Square310x310Logo.png",
  "StoreLogo.png", "android", "ios", "preview",
]) {
  rmSync(join(output, name), { recursive: true, force: true });
}

console.log("compiled src-tauri/AppIcon.icon for macOS 26+");
