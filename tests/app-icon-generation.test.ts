import { beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const root = new URL("..", import.meta.url).pathname;
const icons = join(root, "src-tauri", "icons");
let generation = Bun.spawnSync(["bun", "run", "icon"], {
  cwd: root,
  stdout: "pipe",
  stderr: "pipe",
});

beforeAll(() => {
  expect(generation.exitCode, generation.stderr.toString()).toBe(0);
});

describe("macOS application icon", () => {
  test("compiles distinct system-selected Default and Dark appearances", async () => {
    const document = join(icons, "AppIcon.icon");
    const manifest = JSON.parse(
      readFileSync(join(document, "icon.json"), "utf8"),
    ) as {
      groups?: Array<{
        layers?: Array<{
          imageName?: string;
          "image-name"?: string;
          "opacity-specializations"?: Array<{
            appearance?: string;
            value?: number;
          }>;
        }>;
      }>;
    };
    const layers = manifest.groups?.flatMap((group) => group.layers ?? []) ?? [];

    expect(layers.map((layer) => layer["image-name"] ?? layer.imageName)).toEqual([
      "app-icon-default.svg",
      "app-icon-dark.svg",
    ]);
    expect(layers[0]?.["opacity-specializations"]).toContainEqual({
      appearance: "dark",
      value: 0,
    });
    expect(layers[1]?.["opacity-specializations"]).toContainEqual({
      appearance: "dark",
      value: 1,
    });

    const previewDir = mkdtempSync(join(tmpdir(), "prisena-icon-"));
    const render = (rendition: "Default" | "Dark") => {
      const output = join(previewDir, `${rendition}.png`);
      const result = Bun.spawnSync([
        "/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool",
        document,
        "--export-image",
        "--output-file",
        output,
        "--platform",
        "macOS",
        "--rendition",
        rendition,
        "--width",
        "256",
        "--height",
        "256",
        "--scale",
        "1",
      ]);
      expect(result.exitCode, result.stderr.toString()).toBe(0);
      return Bun.file(output).arrayBuffer();
    };

    const defaultPreview = await render("Default");
    const darkPreview = await render("Dark");
    expect(defaultPreview).not.toEqual(darkPreview);
    expect(Bun.file(join(icons, "Assets.car")).size).toBeGreaterThan(0);
    expect(Bun.file(join(icons, "AppIcon.icns")).size).toBeGreaterThan(0);
  });
});
