/** Start the native CLI with the Host features of the shared build selection. */
import { readFileSync } from "node:fs";
import { parseBuildSelection } from "./build-selection";
import { loadManifests } from "./format-plugins";

const [command, ...args] = Bun.argv.slice(2);
if (command !== "build" && command !== "dev") {
  throw new Error("Expected a native build or dev command");
}
const config = process.env.PRISENA_BUILD_CONFIG ?? "build-configs/default.json";
const selection = parseBuildSelection(JSON.parse(readFileSync(config, "utf8")), loadManifests(process.cwd()));
const features = selection.remoteSources
  ? ["--features", selection.plugins.includes("parquet") ? "remote-sources,development-loopback" : "remote-sources"]
  : [];
const result = Bun.spawnSync(["bun", "run", "--bun", "tauri", command, ...features, ...args], {
  stdin: "inherit",
  stdout: "inherit",
  stderr: "inherit",
});
process.exit(result.exitCode ?? 1);
