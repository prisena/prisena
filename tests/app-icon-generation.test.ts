import { beforeAll, describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, statSync } from "node:fs";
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

/**
 * Sample points in 1024-space, each chosen as the point of maximum clearance
 * from every plate boundary within its coverage class, so a patch stays pure.
 *
 * The pairs below straddle one plate's outline each. That is deliberate: plate
 * 3's *exclusive* area is a thin sliver — 27px of clearance at its widest — so
 * comparing exclusive regions measures a region the eye barely sees. What makes
 * three plates readable is the step across each outline where it crosses the
 * plate behind it, and that is what these assert.
 */
const GROUND = { x: 120, y: 908 } as const;
const PLATE_1 = { x: 190, y: 272 } as const;
const PLATE_2 = { x: 774, y: 336 } as const;
const PLATE_1_UNDER_2 = { x: 358, y: 366 } as const;
const PLATE_2_UNDER_3 = { x: 794, y: 748 } as const;

/** Weber-style separation across one outline. Unsigned: either side may be lighter. */
const OUTLINE_STEP = 0.1;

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

const toLinear = (byte: number) => {
  const value = byte / 255;
  return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
};

function luminance(image: Image, x0: number, y0: number, x1: number, y1: number) {
  let total = 0;
  let count = 0;
  for (let y = Math.floor(y0); y < Math.ceil(y1); y += 1) {
    for (let x = Math.floor(x0); x < Math.ceil(x1); x += 1) {
      const index = (y * image.width + x) * 4;
      total += 0.2126 * toLinear(image.rgba[index])
        + 0.7152 * toLinear(image.rgba[index + 1])
        + 0.0722 * toLinear(image.rgba[index + 2]);
      count += 1;
    }
  }
  return total / count;
}

/** Mean luminance of a patch centred on a 1024-space point. */
function patch(image: Image, spot: { x: number; y: number }, half: number) {
  const scale = image.width / 1024;
  return luminance(
    image,
    (spot.x - half) * scale, (spot.y - half) * scale,
    (spot.x + half) * scale, (spot.y + half) * scale,
  );
}

const separation = (a: number, b: number) => Math.abs(a - b) / Math.max(a, b);

/** Relative luminance of a hex fill, for the mono-survival ladder. */
function fillLuminance(hex: string) {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16));
  return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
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

const asset = (name: string) => readFileSync(join(document, "Assets", name), "utf8");

let generation: ReturnType<typeof Bun.spawnSync>;
beforeAll(() => {
  generation = Bun.spawnSync(["bun", "run", "icon"], { cwd: root, stdout: "pipe", stderr: "pipe" });
  expect(generation.exitCode, generation.stderr?.toString()).toBe(0);
}, 60_000);

describe("macOS application icon", () => {
  test("tracks four real material groups in front-to-back order", () => {
    const manifest = JSON.parse(readFileSync(join(document, "icon.json"), "utf8"));
    expect(manifest.groups).toHaveLength(4);
    expect(manifest.groups.map((group: any) => group.layers[0]["image-name"])).toEqual([
      "plate-3-default.svg", "plate-2-default.svg", "plate-1-default.svg", "ground-default.svg",
    ]);
    expect(manifest.groups.slice(0, 3).map((group: any) => group.specular)).toEqual([true, true, true]);
    expect(manifest.groups.slice(0, 3).map((group: any) => group.translucency.value)).toEqual([0.62, 0.72, 0.62]);
    expect(manifest.groups[3].specular).toBe(false);
    expect(manifest.groups[3].translucency.enabled).toBe(false);
    for (const group of manifest.groups) {
      expect(group.layers[0]["opacity-specializations"]).toContainEqual({ appearance: "dark", value: 0 });
      expect(group.layers[1]["opacity-specializations"]).toContainEqual({ appearance: "dark", value: 1 });
    }
  });

  test("keeps flat opaque source artwork and the fanned tilt", () => {
    const names = [
      "plate-1-default.svg", "plate-1-dark.svg", "plate-2-default.svg", "plate-2-dark.svg",
      "plate-3-default.svg", "plate-3-dark.svg", "ground-default.svg", "ground-dark.svg",
    ];
    for (const name of names) {
      const source = asset(name);
      expect(source, name).not.toMatch(/<(filter|linearGradient|radialGradient|mask)\b/);
      expect(source, name).not.toMatch(/\b(opacity|filter)=/);
    }

    // The tilt is the composition. Front to back the plates lean further over,
    // which is what reads as a fanned stack rather than a concentric target.
    const tilt = [3, 2, 1].map((index) => {
      const match = asset(`plate-${index}-default.svg`).match(/rotate\((-?[\d.]+)\s/);
      expect(match, `plate ${index} carries a rotation`).not.toBeNull();
      return Number(match![1]);
    });
    expect(tilt.every((angle) => angle < 0)).toBe(true);
    expect(tilt.map(Math.abs)).toEqual([...tilt.map(Math.abs)].sort((a, b) => a - b));
    // tilt runs front to back, so the fan's spread is the back plate's lean
    // minus the front plate's. Below a few degrees the stack stops reading as
    // fanned and starts reading as three concentric rectangles.
    expect(Math.abs(tilt[2]) - Math.abs(tilt[0])).toBeGreaterThanOrEqual(5);

    // Dark and Default must agree on geometry and differ only in fill, or the
    // two appearances are two different marks.
    for (const index of [1, 2, 3]) {
      const strip = (svg: string) => svg.replace(/fill="#[0-9A-Fa-f]{6}"/g, "");
      expect(strip(asset(`plate-${index}-dark.svg`))).toBe(strip(asset(`plate-${index}-default.svg`)));
    }
  });

  test("separates the plates by luminance so the mark survives mono", () => {
    // Tinted and clear renditions are derived from luminance alone. Hue does no
    // work there, so the three fills must already form a ladder without it. An
    // earlier palette had plates 2 and 3 within 0.006 of each other and the
    // front plate vanished in every derived rendition.
    for (const appearance of ["default", "dark"]) {
      const ladder = [1, 3, 2].map((index) => {
        const fill = asset(`plate-${index}-${appearance}.svg`).match(/fill="(#[0-9A-Fa-f]{6})"/)?.[1];
        expect(fill, `plate ${index} ${appearance} fill`).toBeDefined();
        return fillLuminance(fill!);
      });
      expect(ladder, `${appearance} ladder ascends`).toEqual([...ladder].sort((a, b) => a - b));
      for (let step = 1; step < ladder.length; step += 1) {
        expect(ladder[step] - ladder[step - 1], `${appearance} ladder step ${step}`)
          .toBeGreaterThanOrEqual(0.08);
      }
    }
  });

  test("keeps every plate outline visible in every system rendition", () => {
    // One assertion per outline. Plate 1's is against bare ground; the other two
    // are against the plate they cross, because that is the only place their
    // outline is visible at all.
    for (const size of [256, 32] as const) {
      const half = size === 256 ? 14 : 26;
      for (const rendition of renditions) {
        const image = render(rendition, size);
        const ground = patch(image, GROUND, half);
        const plate1 = patch(image, PLATE_1, half);
        const plate2 = patch(image, PLATE_2, half);
        const under2 = patch(image, PLATE_1_UNDER_2, half);
        const under3 = patch(image, PLATE_2_UNDER_3, half);

        expect(separation(ground, plate1), `${rendition} ${size}px plate 1 outline`)
          .toBeGreaterThanOrEqual(OUTLINE_STEP);
        expect(separation(plate1, under2), `${rendition} ${size}px plate 2 outline`)
          .toBeGreaterThanOrEqual(OUTLINE_STEP);
        expect(separation(plate2, under3), `${rendition} ${size}px plate 3 outline`)
          .toBeGreaterThanOrEqual(OUTLINE_STEP);
      }
    }
  });

  test("keeps Default and Dark genuinely different pictures", () => {
    const whole = (image: Image) => luminance(image, 0, 0, image.width, image.height);
    const light = whole(render("Default", 256));
    const dark = whole(render("Dark", 256));
    expect(Math.abs(light - dark) / light).toBeGreaterThanOrEqual(0.03);
  });

  test("emits the bundle and Tauri window icons without legacy fallbacks", () => {
    expect(Bun.file(join(icons, "Assets.car")).size).toBeGreaterThan(0);
    expect(Bun.file(join(icons, "AppIcon.icns")).size).toBeGreaterThan(0);
    const png = decodePng(join(icons, "AppIcon.png"));
    expect(png.width).toBeGreaterThanOrEqual(128);
    expect(png.height).toBe(png.width);
    for (const name of ["icon.png", "icon.icns", "icon.ico", "AppIcon.icon"]) {
      expect(existsSync(join(icons, name)), name).toBe(false);
    }
  });

  test("keeps unchanged Tauri icon inputs fresh across repeated generation", () => {
    const inputs = ["AppIcon.icns", "AppIcon.png"].map((name) => {
      const path = join(icons, name);
      return { path, bytes: readFileSync(path), mtime: statSync(path).mtimeMs };
    });
    const result = Bun.spawnSync(["bun", "run", "icon"], { cwd: root, stdout: "pipe", stderr: "pipe" });
    expect(result.exitCode, result.stderr.toString()).toBe(0);
    for (const { path, bytes, mtime } of inputs) {
      expect(readFileSync(path).equals(bytes), path).toBe(true);
      expect(statSync(path).mtimeMs, path).toBe(mtime);
    }
  }, 60_000);
});
