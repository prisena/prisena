// Rounded rectangles with a tunable corner profile, from circular through
// superellipse, emitted as one closed cubic path.
//
// Why not just use `rx` on a <rect>? Two reasons. The corner profile has to be
// adjustable, because whether these corners are circular is a question we answer
// by measurement rather than taste. And the shape is needed as path data, since
// every band in the glass stack is a stroke on an inset copy of this outline.

export interface SquircleRect {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  readonly radius: number;
}

/**
 * Superellipse exponent. 2 is a plain circular arc, 5 is roughly the squarest
 * shape Apple ships for icon masks.
 *
 * Measured, not chosen: fitting |u/r|^n + |v/r|^n = 1 to the concept's outer
 * mask gives a mean residual of 0.003 at n=2 against 0.069 at n=4, and its plate
 * corners agree (0.12 against 0.24). The concept uses plain circular corners
 * throughout, so that is the default here.
 *
 * A higher exponent is the better shape in the abstract — a circular arc meeting
 * a straight edge leaves a curvature discontinuity that a lit rim reveals as
 * four pasted arcs — so this stays a parameter rather than a constant.
 */
const DEFAULT_EXPONENT = 2;

/** Samples per corner before Catmull-Rom smoothing. */
const CORNER_SAMPLES = 8;

/** Interior samples per straight edge, so smoothing cannot bow them. */
const EDGE_SAMPLES = 2;

type Point = readonly [number, number];
type Vector = readonly [number, number];

function round(value: number): number {
  return Math.round(value * 100) / 100;
}

/**
 * Sample one superellipse corner. `centre` is the corner's arc centre — the
 * point a circular corner of the same radius would be struck from, not the box
 * corner — and `from`/`to` are axis-aligned offsets of length `radius` pointing
 * at the two tangent points. The curve is
 *   centre + from·cos(t)^(2/n) + to·sin(t)^(2/n),  t in [0, pi/2]
 * which passes through both tangent points and satisfies |u/r|^n + |v/r|^n = 1.
 * Anchoring at the box corner instead mirrors the curve into a concave notch.
 */
function sampleCorner(centre: Point, from: Vector, to: Vector, exponent: number): Point[] {
  const exp = 2 / exponent;
  const points: Point[] = [];
  for (let i = 0; i <= CORNER_SAMPLES; i += 1) {
    const t = (i / CORNER_SAMPLES) * (Math.PI / 2);
    const a = Math.cos(t) ** exp;
    const b = Math.sin(t) ** exp;
    points.push([centre[0] + from[0] * a + to[0] * b, centre[1] + from[1] * a + to[1] * b]);
  }
  return points;
}

function sampleEdge(from: Point, to: Point): Point[] {
  const points: Point[] = [];
  for (let i = 1; i <= EDGE_SAMPLES; i += 1) {
    const t = i / (EDGE_SAMPLES + 1);
    points.push([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t]);
  }
  return points;
}

/**
 * Closed cubic path through `points`, using the uniform Catmull-Rom to Bezier
 * identity. Collinear runs stay collinear, so the straight edges survive intact.
 */
function catmullRom(points: readonly Point[]): string {
  const count = points.length;
  const at = (i: number): Point => points[((i % count) + count) % count];
  let d = `M ${round(points[0][0])} ${round(points[0][1])}`;
  for (let i = 0; i < count; i += 1) {
    const p0 = at(i - 1);
    const p1 = at(i);
    const p2 = at(i + 1);
    const p3 = at(i + 2);
    const c1x = p1[0] + (p2[0] - p0[0]) / 6;
    const c1y = p1[1] + (p2[1] - p0[1]) / 6;
    const c2x = p2[0] - (p3[0] - p1[0]) / 6;
    const c2y = p2[1] - (p3[1] - p1[1]) / 6;
    d += ` C ${round(c1x)} ${round(c1y)} ${round(c2x)} ${round(c2y)} ${round(p2[0])} ${round(p2[1])}`;
  }
  return `${d} Z`;
}

/** SVG path data for a rounded rectangle with superellipse corners, clockwise. */
export function squirclePath(rect: SquircleRect, exponent = DEFAULT_EXPONENT): string {
  const { x, y, width, height } = rect;
  const r = Math.max(0, Math.min(rect.radius, Math.min(width, height) / 2));
  if (r === 0) {
    return `M ${x} ${y} H ${x + width} V ${y + height} H ${x} Z`;
  }

  const right = x + width;
  const bottom = y + height;

  // Clockwise from the left edge: each corner enters on one edge and leaves on
  // the next, so the tangent points chain without duplicates.
  const topLeft = sampleCorner([x + r, y + r], [-r, 0], [0, -r], exponent);
  const topRight = sampleCorner([right - r, y + r], [0, -r], [r, 0], exponent);
  const bottomRight = sampleCorner([right - r, bottom - r], [r, 0], [0, r], exponent);
  const bottomLeft = sampleCorner([x + r, bottom - r], [0, r], [-r, 0], exponent);

  const points: Point[] = [
    ...topLeft,
    ...sampleEdge(topLeft[topLeft.length - 1], topRight[0]),
    ...topRight,
    ...sampleEdge(topRight[topRight.length - 1], bottomRight[0]),
    ...bottomRight,
    ...sampleEdge(bottomRight[bottomRight.length - 1], bottomLeft[0]),
    ...bottomLeft,
    ...sampleEdge(bottomLeft[bottomLeft.length - 1], topLeft[0]),
  ];

  return catmullRom(points);
}

/** Shrink a rect toward its centre, keeping the corner profile proportional. */
export function insetRect(rect: SquircleRect, amount: number): SquircleRect {
  return {
    x: rect.x + amount,
    y: rect.y + amount,
    width: Math.max(0, rect.width - amount * 2),
    height: Math.max(0, rect.height - amount * 2),
    radius: Math.max(0, rect.radius - amount),
  };
}
