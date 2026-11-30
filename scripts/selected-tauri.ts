/** Start the native CLI with the Host features and bundle metadata of the build selection. */
import { readFileSync } from "node:fs";
import { parseBuildSelection } from "./build-selection";
import { loadManifests } from "./format-plugins";

const [command, ...args] = Bun.argv.slice(2);
if (command !== "build" && command !== "dev") {
  throw new Error("Expected a native build or dev command");
}
const config = process.env.PRISENA_BUILD_CONFIG ?? "build-configs/default.json";
const manifests = loadManifests(process.cwd());
const selection = parseBuildSelection(JSON.parse(readFileSync(config, "utf8")), manifests);
const features = selection.remoteSources
  ? ["--features", selection.plugins.includes("parquet") ? "remote-sources,development-loopback" : "remote-sources"]
  : [];
const hasLocalParquet = manifests.some((plugin) => selection.plugins.includes(plugin.id)
  && plugin.formatId === "parquet"
  && plugin.open.picker === "file"
  && plugin.sources.includes("localFile")
  && [".parquet", ".pq"].every((extension) => plugin.recognition.extensions.includes(extension)));
const association = command === "build" && process.platform === "darwin" && hasLocalParquet
  ? ["--config", JSON.stringify({ bundle: { macOS: { infoPlist: "ParquetDocumentTypes.plist" } } })]
  : [];
const result = Bun.spawnSync(["bun", "run", "--bun", "tauri", command, ...features, ...association, ...args], {
  stdin: "inherit",
  stdout: "inherit",
  stderr: "inherit",
});
process.exit(result.exitCode ?? 1);
