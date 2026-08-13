import { beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateSync } from "node:zlib";

const root = new URL("..", import.meta.url).pathname;
const document = join(root, "src-tauri", "AppIcon.icon");
const icons = join(root, "src-tauri", "icons");
const previewDir = mkdtempSync(join(tmpdir(), "prisena-icon-"));
const renditions = [
  "Default", "Dark", "ClearLight", "ClearDark", "TintedLight", "TintedDark",
] as const;

type Image = { width: number; height: number; rgba: Uint8Array };

function decodePng(path: string): Image {
  const png = readFileSync(path);
  expect(png.subarray(0, 8).toString("hex")).toBe("89504e470d0a1a0a");
  let offset = 8;
  let width = 0;
  let height = 0;
  let colorType = 0;
  let bitDepth = 0;
  const payloads: Buffer[] = [];
  while (offset < png.length) {
    const length = png.readUInt32BE(offset);
    const type = png.subarray(offset + 4, offset + 8).toString("ascii");
    const payload = png.subarray(offset + 8, offset + 8 + length);
    if (type === "IHDR") {
      width = payload.readUInt32BE(0);
      height = payload.readUInt32BE(4);
      bitDepth = payload[8];
      expect([8, 16]).toContain(bitDepth);
      colorType = payload[9];
    } else if (type === "IDAT") payloads.push(payload);
    offset += length + 12;
  }
  expect([2, 6]).toContain(colorType);
  const channels = colorType === 6 ? 4 : 3;
  const bytesPerSample = bitDepth / 8;
  const bytesPerPixel = channels * bytesPerSample;
  const stride = width * bytesPerPixel;
  const raw = inflateSync(Buffer.concat(payloads));
  const decoded = new Uint8Array(height * stride);
  const paeth = (a: number, b: number, c: number) => {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
  };
  for (let y = 0; y < height; y += 1) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x += 1) {
      const value = raw[y * (stride + 1) + x + 1];
      const here = y * stride + x;
      const left = x >= bytesPerPixel ? decoded[here - bytesPerPixel] : 0;
      const up = y > 0 ? decoded[here - stride] : 0;
      const upperLeft = y > 0 && x >= bytesPerPixel ? decoded[here - stride - bytesPerPixel] : 0;
      const predictor = filter === 0 ? 0
        : filter === 1 ? left
          : filter === 2 ? up
            : filter === 3 ? Math.floor((left + up) / 2)
              : filter === 4 ? paeth(left, up, upperLeft)
                : (() => { throw new Error(`unsupported PNG filter ${filter}`); })();
      decoded[here] = (value + predictor) & 0xff;
    }
  }
  const rgba = new Uint8Array(width * height * 4);
  for (let pixel = 0; pixel < width * height; pixel += 1) {
    const source = pixel * bytesPerPixel;
    rgba[pixel * 4] = decoded[source];
    rgba[pixel * 4 + 1] = decoded[source + bytesPerSample];
    rgba[pixel * 4 + 2] = decoded[source + bytesPerSample * 2];
    rgba[pixel * 4 + 3] = channels === 4 ? decoded[source + bytesPerSample * 3] : 255;
  }
  return { width, height, rgba };
}

function luminance(image: Image, x0: number, y0: number, x1: number, y1: number) {
  let total = 0;
  let count = 0;
  const linear = (byte: number) => {
    const value = byte / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  };
  for (let y = Math.floor(y0); y < Math.ceil(y1); y += 1) {
    for (let x = Math.floor(x0); x < Math.ceil(x1); x += 1) {
      const index = (y * image.width + x) * 4;
      total += 0.2126 * linear(image.rgba[index])
        + 0.7152 * linear(image.rgba[index + 1])
        + 0.0722 * linear(image.rgba[index + 2]);
      count += 1;
    }
  }
  return total / count;
}

function render(rendition: typeof renditions[number], size: 256 | 32) {
  const output = join(previewDir, `${rendition}-${size}.png`);
  const result = Bun.spawnSync([
    "/Applications/Xcode.app/Contents/Applications/Icon Composer.app/Contents/Executables/ictool",
    document, "--export-image", "--output-file", output, "--platform", "macOS",
    "--rendition", rendition, "--width", String(size), "--height", String(size), "--scale", "1",
  ]);
  expect(result.exitCode, result.stderr.toString()).toBe(0);
  return decodePng(output);
}

let generation: ReturnType<typeof Bun.spawnSync>;
beforeAll(() => {
  generation = Bun.spawnSync(["bun", "run", "icon"], { cwd: root, stdout: "pipe", stderr: "pipe" });
  expect(generation.exitCode, generation.stderr.toString()).toBe(0);
});

describe("macOS application icon", () => {
  test("tracks four real material groups in front-to-back order", () => {
    const manifest = JSON.parse(readFileSync(join(document, "icon.json"), "utf8"));
    expect(manifest.groups).toHaveLength(4);
    expect(manifest.groups.map((group: any) => group.layers[0]["image-name"])).toEqual([
      "pane-3-default.svg", "pane-2-default.svg", "pane-1-default.svg", "beam-ground-default.svg",
    ]);
    expect(manifest.groups.slice(0, 3).map((group: any) => group.specular)).toEqual([true, true, true]);
    expect(manifest.groups.slice(0, 3).map((group: any) => group.translucency.value)).toEqual([0.95, 0.8, 0.7]);
    expect(manifest.groups[3].specular).toBe(false);
    expect(manifest.groups[3].translucency.enabled).toBe(false);
    for (const group of manifest.groups) {
      expect(group.layers[0]["opacity-specializations"]).toContainEqual({ appearance: "dark", value: 0 });
      expect(group.layers[1]["opacity-specializations"]).toContainEqual({ appearance: "dark", value: 1 });
    }
  });

  test("keeps flat opaque source geometry and a monotonic beam", () => {
    const assets = join(document, "Assets");
    const sources = [
      "pane-1-default.svg", "pane-1-dark.svg", "pane-2-default.svg", "pane-2-dark.svg",
      "pane-3-default.svg", "pane-3-dark.svg", "beam-ground-default.svg", "beam-ground-dark.svg",
    ].map((name) => readFileSync(join(assets, name), "utf8"));
    for (const source of sources) {
      expect(source).not.toMatch(/<(filter|linearGradient|radialGradient|mask)\b/);
      expect(source).not.toMatch(/\b(opacity|filter)=/);
    }
    const beam = sources[6].match(/points="([^"]+)"/)?.[1];
    expect(beam).toBeDefined();
    expect(sources[6]).toContain('fill="#E7F0F5"');
    expect(sources[6]).toContain('fill="#0D3E50"');
    expect(sources[7]).toContain('fill="#04090F"');
    expect(sources[7]).toContain('fill="#7CE8FF"');
    const xs = beam!.split(/\s+/).map((pair) => Number(pair.split(",")[0]));
    expect(xs.slice(0, 8).every((x, index, all) => index === 0 || x > all[index - 1])).toBe(true);
    expect(xs.slice(8).every((x, index, all) => index === 0 || x < all[index - 1])).toBe(true);
  });

  test("keeps the beam legible in every system rendition", () => {
    const fullSize = new Map(renditions.map((rendition) => [rendition, render(rendition, 256)]));
    for (const [rendition, image] of fullSize) {
      const scale = image.width / 1024;
      for (const x of [292, 572, 792]) {
        const beam = luminance(image, (x - 12) * scale, 500 * scale, (x + 12) * scale, 524 * scale);
        const glass = luminance(image, (x - 12) * scale, 380 * scale, (x + 12) * scale, 404 * scale);
        expect(Math.abs(beam - glass) / glass, `${rendition} pane at x=${x}`).toBeGreaterThanOrEqual(0.2);
      }
      const bareBeam = luminance(image, 110 * scale, 500 * scale, 134 * scale, 524 * scale);
      const ground = luminance(image, 110 * scale, 380 * scale, 134 * scale, 404 * scale);
      expect(Math.abs(bareBeam - ground) / ground, `${rendition} beam versus ground`).toBeGreaterThanOrEqual(0.5);
    }

    const defaultImage = fullSize.get("Default")!;
    const darkImage = fullSize.get("Dark")!;
    const whole = (image: Image) => luminance(image, 0, 0, image.width, image.height);
    expect(Math.abs(whole(defaultImage) - whole(darkImage)) / whole(defaultImage)).toBeGreaterThanOrEqual(0.03);

    for (const rendition of renditions) {
      const image = render(rendition, 32);
      const beam = luminance(image, 3, 15, 29, 17);
      const neighbours = (
        luminance(image, 3, 12, 29, 14) + luminance(image, 3, 18, 29, 20)
      ) / 2;
      expect(Math.abs(beam - neighbours) / neighbours, `${rendition} at 32pt`).toBeGreaterThanOrEqual(0.25);
    }
  });

  test("emits both non-empty bundle artefacts", () => {
    expect(Bun.file(join(icons, "Assets.car")).size).toBeGreaterThan(0);
    expect(Bun.file(join(icons, "AppIcon.icns")).size).toBeGreaterThan(0);
  });
});
