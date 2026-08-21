// Edge-refraction displacement maps, the technique behind `shuding/liquid-glass`
// and `liquid-glass-react`.
//
// `feDisplacementMap` moves each source pixel by
//   offset = scale * (channel - 0.5)
// reading X from one channel and Y from another. So a map that stores 0.5 in
// both channels is a no-op, and anything away from 0.5 bends the backdrop.
//
// Real glass only bends light where the surface is not flat, which on a plate is
// the bevelled rim. We therefore encode the outward surface normal, faded to
// zero over the bevel width: the rim samples the backdrop from slightly outside
// itself, compressing it into a thin lensed band, and the flat interior stays
// pixel-identical to what is behind it.

export interface RefractionMapOptions {
  /** Plate width in icon user units. */
  readonly width: number;
  /** Plate height in icon user units. */
  readonly height: number;
  /** Corner radius in icon user units. */
  readonly radius: number;
  /** Bevel depth in icon user units; refraction fades to zero across it. */
  readonly bevel: number;
  /** Longest edge of the generated bitmap, in pixels. */
  readonly resolution?: number;
}

const DEFAULT_RESOLUTION = 384;

/** Falloff exponent: higher concentrates the bend nearer the rim. */
const FALLOFF = 1.8;

/**
 * Signed distance to a rounded rectangle centred on the origin, negative inside.
 * The plate is drawn as a superellipse rather than this exact shape, but the two
 * differ by well under a pixel inside the bevel, and a displacement map is
 * smooth by construction, so the approximation is invisible.
 */
function roundedRectDistance(
  px: number,
  py: number,
  halfWidth: number,
  halfHeight: number,
  radius: number,
): number {
  const qx = Math.abs(px) - (halfWidth - radius);
  const qy = Math.abs(py) - (halfHeight - radius);
  const outsideX = Math.max(qx, 0);
  const outsideY = Math.max(qy, 0);
  return Math.hypot(outsideX, outsideY) + Math.min(Math.max(qx, qy), 0) - radius;
}

/**
 * Render the map to a PNG data URL. Inlining it keeps the exported SVG
 * self-contained, which a `backdrop-filter`-based approach could never be.
 */
export function createRefractionMap(options: RefractionMapOptions): string {
  const { width, height, radius, bevel } = options;
  const longest = options.resolution ?? DEFAULT_RESOLUTION;
  const scale = longest / Math.max(width, height);
  const mapWidth = Math.max(2, Math.round(width * scale));
  const mapHeight = Math.max(2, Math.round(height * scale));

  const canvas = document.createElement("canvas");
  canvas.width = mapWidth;
  canvas.height = mapHeight;
  const context = canvas.getContext("2d");
  if (!context) return "";

  const image = context.createImageData(mapWidth, mapHeight);
  const data = image.data;

  const halfWidth = width / 2;
  const halfHeight = height / 2;
  // One map pixel expressed in icon user units, used for the normal's gradient.
  const step = 1 / scale;

  for (let row = 0; row < mapHeight; row += 1) {
    const py = (row + 0.5) * step - halfHeight;
    for (let column = 0; column < mapWidth; column += 1) {
      const px = (column + 0.5) * step - halfWidth;

      const distance = roundedRectDistance(px, py, halfWidth, halfHeight, radius);
      // Depth below the rim; negative outside the plate, where nothing is drawn.
      const depth = -distance;

      let dx = 0;
      let dy = 0;
      if (depth >= 0 && depth < bevel) {
        // Central differences give the outward normal without special-casing
        // the corner, edge, and interior regions of the distance field.
        const gx =
          roundedRectDistance(px + step, py, halfWidth, halfHeight, radius) -
          roundedRectDistance(px - step, py, halfWidth, halfHeight, radius);
        const gy =
          roundedRectDistance(px, py + step, halfWidth, halfHeight, radius) -
          roundedRectDistance(px, py - step, halfWidth, halfHeight, radius);
        const length = Math.hypot(gx, gy) || 1;
        const strength = (1 - depth / bevel) ** FALLOFF;
        dx = (gx / length) * strength;
        dy = (gy / length) * strength;
      }

      const offset = (row * mapWidth + column) * 4;
      // 0.5 is the neutral point; the filter's `scale` sets the pixel amplitude.
      data[offset] = Math.round((0.5 + dx * 0.5) * 255);
      data[offset + 1] = Math.round((0.5 + dy * 0.5) * 255);
      data[offset + 2] = 255;
      data[offset + 3] = 255;
    }
  }

  context.putImageData(image, 0, 0);
  return canvas.toDataURL("image/png");
}
