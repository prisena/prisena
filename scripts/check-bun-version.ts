/** Fail fast when the active Bun does not match package.json's exact pin. */

type PackageManifest = {
  packageManager?: unknown;
};

const manifest = await Bun.file(new URL("../package.json", import.meta.url)).json() as PackageManifest;
const packageManager = manifest.packageManager;

if (typeof packageManager !== "string" || !packageManager.startsWith("bun@")) {
  console.error("package.json must declare an exact Bun packageManager version.");
  process.exit(1);
}

const requiredVersion = packageManager.slice("bun@".length);

if (Bun.version !== requiredVersion) {
  console.error(`Prisena requires ${packageManager}; running bun@${Bun.version}.`);
  console.error("Install or select the pinned Bun version and retry.");
  process.exit(1);
}
