import { useId } from "react";

// The mark is the optical stack: three inspection layers pierced by one focused
// beam. Geometry is derived once at module load from a single plane projection,
// so every slab, hole, and the tile itself share the same perspective and the
// same corner language. Color lives in CSS variables; the shapes do not change
// between themes.

const VIEW = 512;
const CX = VIEW / 2;

const GEOM = {
  y0: 68, // screen y of the top slab's back edge
  pitch: 96, // screen gap to the next slab, before it spreads
  halfW: 155, // half width of the top slab, the narrowest one
  squash: 0.43, // vertical foreshortening of the horizontal plane
  persp: 0.34, // camera tilt down the depth axis: far edge against near edge
  yaw: 0, // camera swing off the centre line; 0 keeps the mark symmetric
  thick: 32, // thickness of the top slab, the thinnest one
  spread: 1.13, // width growth per slab: the stack widens into its base
  thicken: 1.18, // thickness growth per slab, steeper than the width
  slabExponent: 5.2, // superellipse exponent of a slab
  tileExponent: 5, // superellipse exponent of the tile
  holeRatio: 0.335, // hole radius as a fraction of the slab half width
  beamCore: 10, // beam core width
  beamGlow: 30, // beam glow half width
  tileRadius: 255, // half size of the tile, one unit inside the view box
} as const;

type Point = readonly [number, number];
type Shape = { start: Point; segments: { c1: Point; c2: Point; p: Point }[] };
type Slab = {
  top: string;
  bore: string;
  thick: number;
  yBack: number;
  depth: number;
  halfW: number;
  hole: { cy: number; rx: number; ry: number };
};

const round = (n: number) => Math.round(n * 100) / 100;
const pair = (p: Point) => `${round(p[0])} ${round(p[1])}`;

// A superellipse |x|^n + |y|^n = 1, sampled and fitted with Catmull-Rom derived
// cubics. Unit space, so a caller can project it before it becomes path data.
function unitSuperellipse(exponent: number, samples = 24): Shape {
  const points: Point[] = [];
  for (let i = 0; i < samples; i += 1) {
    const t = (i / samples) * Math.PI * 2;
    const c = Math.cos(t);
    const s = Math.sin(t);
    points.push([
      Math.sign(c) * Math.abs(c) ** (2 / exponent),
      Math.sign(s) * Math.abs(s) ** (2 / exponent),
    ]);
  }
  const at = (i: number) => points[(i + samples) % samples];
  const segments = points.map((_, i) => {
    const [p0, p1, p2, p3] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    return {
      c1: [p1[0] + (p2[0] - p0[0]) / 6, p1[1] + (p2[1] - p0[1]) / 6] as Point,
      c2: [p2[0] - (p3[0] - p1[0]) / 6, p2[1] - (p3[1] - p1[1]) / 6] as Point,
      p: p2,
    };
  });
  return { start: points[0], segments };
}

const SLAB_SHAPE = unitSuperellipse(GEOM.slabExponent);
const TILE_SHAPE = unitSuperellipse(GEOM.tileExponent);
// Exponent 2 is a plain circle: the bore is round on the slab's own plane, and
// only the shared projection makes it read wider at the near edge.
const BORE_SHAPE = unitSuperellipse(2);

function pathFrom(shape: Shape, map: (p: Point) => Point) {
  let d = `M${pair(map(shape.start))}`;
  for (const s of shape.segments) {
    d += ` C${pair(map(s.c1))} ${pair(map(s.c2))} ${pair(map(s.p))}`;
  }
  return `${d} Z`;
}

// Normalised so the near edge of a plane lands exactly at halfW * squash,
// which keeps the layout arithmetic below readable.
const PERSP_NORM = 1 / (1 - GEOM.persp);
// How far the far and near edges of a plane reach from its centre, per unit of
// halfW. The near edge reaches further: that is the whole point of the divide.
const BACK_REACH = GEOM.squash / ((1 + GEOM.persp) * PERSP_NORM);
const FRONT_REACH = GEOM.squash / ((1 - GEOM.persp) * PERSP_NORM);
const PLANE_DEPTH = BACK_REACH + FRONT_REACH;

// One horizontal plane under a real projective divide. `persp` tilts the camera
// down the depth axis, `yaw` swings it off the centre line, so the near right
// corner of every plane is the closest thing to the lens and the far left the
// most distant. Without the yaw term the mark is a flat, mirror-symmetric
// elevation: the panes narrow toward the back but never lean.
function planeMap(halfW: number, yMid: number, originX: number) {
  return ([x, y]: Point): Point => {
    const w = (1 - GEOM.persp * y - GEOM.yaw * x) * PERSP_NORM;
    return [originX + (x * halfW) / w, yMid + (y * halfW * GEOM.squash) / w];
  };
}

// The yaw pushes every plane to the right by an amount proportional to its own
// width, which leaves the beam axis and the stack's visual mass pulling in
// opposite directions. Correcting the full lean centres the mass but throws the
// beam well off the tile's centre line; correcting none does the reverse. Split
// it, so neither is far enough off to read as a mistake.
const AXIS = (() => {
  const widest = GEOM.halfW * GEOM.spread ** 2;
  const map = planeMap(widest, 0, 0);
  const xs = [SLAB_SHAPE.start, ...SLAB_SHAPE.segments.map((s) => s.p)].map((p) => map(p)[0]);
  const lean = (Math.min(...xs) + Math.max(...xs)) / 2;
  return CX - lean * 0.55;
})();

function slab(index: number): Slab {
  const scale = GEOM.spread ** index;
  const halfW = GEOM.halfW * scale;
  const depth = halfW * PLANE_DEPTH;
  // The gap to the slab above opens up along with the slabs themselves.
  let yBack = GEOM.y0;
  for (let k = 0; k < index; k += 1) yBack += GEOM.pitch * GEOM.spread ** k;
  const yMid = yBack + halfW * BACK_REACH;
  const map = planeMap(halfW, yMid, AXIS);
  return {
    top: pathFrom(SLAB_SHAPE, map),
    bore: pathFrom(BORE_SHAPE, ([x, y]) => map([x * GEOM.holeRatio, y * GEOM.holeRatio])),
    thick: GEOM.thick * GEOM.thicken ** index,
    yBack,
    depth,
    halfW,
    hole: {
      cy: yMid,
      rx: (GEOM.holeRatio * halfW) / PERSP_NORM,
      ry: (GEOM.holeRatio * halfW * PLANE_DEPTH) / 2,
    },
  };
}

const SLABS = [slab(0), slab(1), slab(2)];
// The stack is seen from above, so the top slab is the nearest one: paint from
// the bottom of the stack upward and let each slab occlude the one under it.
// The widening base still sits behind, which is what reads as a pedestal.
const PAINT_ORDER = SLABS.map((slab, index) => ({
  slab,
  index,
  above: SLABS[index - 1] as Slab | undefined,
})).reverse();
const TILE = pathFrom(TILE_SHAPE, ([x, y]) => [
  CX + x * GEOM.tileRadius,
  CX + y * GEOM.tileRadius,
]);
const STACK_BOTTOM = SLABS[2].yBack + SLABS[2].depth + SLABS[2].thick;
const BEAM_ENTRY = SLABS[0].hole.cy;
const BEAM_EXIT = STACK_BOTTOM - 26;

// The free-air glow is a cone, not a bar: it is tightest at the bore it is
// entering or leaving and opens out into the tile.
const cone = (yNarrow: number, yWide: number) => {
  const narrow = GEOM.beamGlow * 0.85;
  const wide = GEOM.beamGlow * 2.4;
  return (
    `M${round(AXIS - narrow)} ${round(yNarrow)} L${round(AXIS + narrow)} ${round(yNarrow)} ` +
    `L${round(AXIS + wide)} ${round(yWide)} L${round(AXIS - wide)} ${round(yWide)} Z`
  );
};
const BEAM_CONE_ABOVE = cone(BEAM_ENTRY, 0);
const BEAM_CONE_BELOW = cone(BEAM_EXIT, VIEW);

export function PrisenaMark() {
  const instanceId = useId().replaceAll(":", "");
  const id = (name: string) => `${instanceId}-${name}`;
  const url = (name: string) => `url(#${id(name)})`;

  return (
    <span className="product-mark" aria-hidden="true">
      <svg
        className="product-mark__svg"
        viewBox={`0 0 ${VIEW} ${VIEW}`}
        role="presentation"
        shapeRendering="geometricPrecision"
      >
        <defs>
          <linearGradient id={id("tile")} x1="0" y1="0" x2="0" y2={VIEW} gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-tile-start)" />
            <stop offset="0.5" stopColor="var(--product-mark-tile-mid)" />
            <stop offset="1" stopColor="var(--product-mark-tile-end)" />
          </linearGradient>
          <radialGradient
            id={id("halo")}
            cx="0"
            cy="0"
            r="1"
            gradientUnits="userSpaceOnUse"
            gradientTransform={`translate(${round(AXIS)} 140) scale(280 250)`}
          >
            <stop stopColor="var(--product-mark-halo)" stopOpacity="0.22" />
            <stop offset="0.6" stopColor="var(--product-mark-halo-far)" stopOpacity="0.1" />
            <stop offset="1" stopColor="var(--product-mark-tile-end)" stopOpacity="0" />
          </radialGradient>
          <radialGradient
            id={id("floor")}
            cx="0"
            cy="0"
            r="1"
            gradientUnits="userSpaceOnUse"
            gradientTransform={`translate(${round(AXIS)} ${round(STACK_BOTTOM + 34)}) scale(190 86)`}
          >
            <stop stopColor="var(--product-mark-glow)" stopOpacity="0.36" />
            <stop offset="1" stopColor="var(--product-mark-glow)" stopOpacity="0" />
          </radialGradient>

          {/* Glass body: thinnest where the surface faces the camera, denser at
              the grazing front edge. The tile and the refracted beam read
              through it. */}
          <linearGradient id={id("face")} x1="0.12" y1="0" x2="0.62" y2="1">
            <stop stopColor="var(--product-mark-slab-lit)" stopOpacity="0.88" />
            <stop offset="0.42" stopColor="var(--product-mark-slab)" stopOpacity="0.5" />
            <stop offset="1" stopColor="var(--product-mark-slab-far)" stopOpacity="0.88" />
          </linearGradient>
          {/* The extruded edge is the deepest light path through the material,
              so it stays the most saturated and the most opaque. */}
          <linearGradient id={id("side")} x1="0" y1="0" x2="0" y2="1">
            <stop stopColor="var(--product-mark-slab-side)" stopOpacity="0.95" />
            <stop offset="0.62" stopColor="var(--product-mark-slab-side-deep)" />
            <stop offset="1" stopColor="var(--product-mark-slab-side-bounce)" />
          </linearGradient>
          {/* Fresnel: an inner bevel that lights up where the surface turns
              away from the camera. */}
          <linearGradient id={id("bevel")} x1="0.18" y1="0" x2="0.5" y2="1">
            <stop stopColor="var(--product-mark-rim)" stopOpacity="0.72" />
            <stop offset="0.17" stopColor="var(--product-mark-rim)" stopOpacity="0.06" />
            <stop offset="0.72" stopColor="var(--product-mark-beam)" stopOpacity="0.18" />
            <stop offset="1" stopColor="var(--product-mark-rim-edge)" stopOpacity="0.55" />
          </linearGradient>
          {/* The soft reflection of the light source lying on the polished top
              surface, offset to the back left. */}
          <radialGradient
            id={id("specular")}
            cx="0"
            cy="0"
            r="1"
            gradientTransform="translate(0.5 0.5) scale(0.5)"
          >
            <stop stopColor="var(--product-mark-rim)" stopOpacity="0.34" />
            <stop offset="0.55" stopColor="var(--product-mark-rim)" stopOpacity="0.09" />
            <stop offset="1" stopColor="var(--product-mark-rim)" stopOpacity="0" />
          </radialGradient>
          <linearGradient id={id("tile-sheen")} x1="0" y1="0" x2="0.3" y2="1">
            <stop stopColor="var(--product-mark-rim)" stopOpacity="0.3" />
            <stop offset="0.28" stopColor="var(--product-mark-rim)" stopOpacity="0.04" />
            <stop offset="1" stopColor="var(--product-mark-rim)" stopOpacity="0" />
          </linearGradient>
          <linearGradient id={id("face-rim")} x1="0" y1="0" x2="0.25" y2="1">
            <stop stopColor="var(--product-mark-rim)" stopOpacity="0.95" />
            <stop offset="0.35" stopColor="var(--product-mark-rim-soft)" stopOpacity="0.42" />
            <stop offset="1" stopColor="var(--product-mark-rim-soft)" stopOpacity="0.4" />
          </linearGradient>
          <linearGradient id={id("side-rim")} x1="0" y1="0" x2="0" y2="1">
            <stop stopColor="var(--product-mark-rim-soft)" stopOpacity="0" />
            <stop offset="0.62" stopColor="var(--product-mark-rim-soft)" stopOpacity="0.26" />
            <stop offset="1" stopColor="var(--product-mark-rim-edge)" stopOpacity="0.62" />
          </linearGradient>

          <linearGradient id={id("bore")} x1="0" y1="0" x2="0" y2="1">
            <stop stopColor="var(--product-mark-bore-lit)" />
            <stop offset="1" stopColor="var(--product-mark-bore)" />
          </linearGradient>
          <linearGradient id={id("hole-rim")} x1="0" y1="0" x2="0" y2="1">
            <stop stopColor="var(--product-mark-rim-soft)" stopOpacity="0.55" />
            <stop offset="0.55" stopColor="var(--product-mark-beam)" stopOpacity="0.42" />
            <stop offset="1" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.65" />
          </linearGradient>
          <radialGradient
            id={id("spill")}
            cx="0"
            cy="0"
            r="1"
            gradientTransform="translate(0.5 0.5) scale(0.5)"
          >
            <stop stopColor="var(--product-mark-beam)" stopOpacity="0.3" />
            <stop offset="0.5" stopColor="var(--product-mark-glow)" stopOpacity="0.08" />
            <stop offset="1" stopColor="var(--product-mark-glow)" stopOpacity="0" />
          </radialGradient>
          <radialGradient
            id={id("flare")}
            cx="0"
            cy="0"
            r="1"
            gradientTransform="translate(0.5 0.5) scale(0.5)"
          >
            <stop stopColor="var(--product-mark-beam-core)" stopOpacity="0.5" />
            <stop offset="0.3" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.24" />
            <stop offset="1" stopColor="var(--product-mark-glow)" stopOpacity="0" />
          </radialGradient>

          <linearGradient id={id("beam-x")} x1="0" y1="0" x2="1" y2="0">
            <stop stopColor="var(--product-mark-glow)" stopOpacity="0" />
            <stop offset="0.3" stopColor="var(--product-mark-beam)" stopOpacity="0.5" />
            <stop offset="0.5" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.95" />
            <stop offset="0.7" stopColor="var(--product-mark-beam)" stopOpacity="0.5" />
            <stop offset="1" stopColor="var(--product-mark-glow)" stopOpacity="0" />
          </linearGradient>
          <linearGradient id={id("beam-y")} x1="0" y1="0" x2="0" y2={VIEW} gradientUnits="userSpaceOnUse">
            <stop stopColor="var(--product-mark-beam-pale)" />
            <stop offset="0.2" stopColor="var(--product-mark-beam-core)" />
            <stop offset="0.85" stopColor="var(--product-mark-beam-core)" />
            <stop offset="1" stopColor="var(--product-mark-beam-pale)" />
          </linearGradient>
          <linearGradient
            id={id("beam-fade")}
            x1="0"
            y1="0"
            x2="0"
            y2={VIEW}
            gradientUnits="userSpaceOnUse"
          >
            <stop stopColor="var(--product-mark-beam-air)" stopOpacity="0.5" />
            <stop offset="0.14" stopColor="var(--product-mark-beam-air)" stopOpacity="0.94" />
            <stop offset="0.88" stopColor="var(--product-mark-beam-air)" stopOpacity="0.9" />
            <stop offset="1" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.2" />
          </linearGradient>

          {/* Refraction. The beam is copied inside each slab and bent by a low
              amplitude noise field. This filters the SVG's own SourceGraphic —
              it deliberately does not route a reference filter through CSS
              backdrop-filter, which current WebKit drops. Bounds are pinned to
              the stack so the displacement buffer stays small. */}
          <filter
            id={id("liquid")}
            x="60"
            y="70"
            width="392"
            height="390"
            filterUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feTurbulence
              type="fractalNoise"
              baseFrequency="0.013 0.031"
              numOctaves="2"
              seed="11"
              result="noise"
            />
            <feGaussianBlur in="noise" stdDeviation="2.4" result="soft-noise" />
            <feDisplacementMap
              in="SourceGraphic"
              in2="soft-noise"
              scale="19"
              xChannelSelector="R"
              yChannelSelector="G"
            />
            <feGaussianBlur stdDeviation="1.4" />
          </filter>
          <filter id={id("cast")} x="-20%" y="-20%" width="140%" height="140%">
            <feGaussianBlur stdDeviation="11" />
          </filter>
          <filter id={id("bloom")} x="-70%" y="-20%" width="240%" height="140%">
            <feGaussianBlur stdDeviation="9" />
          </filter>
          <filter id={id("streak-bloom")} x="-20%" y="-600%" width="140%" height="1300%">
            <feGaussianBlur stdDeviation="2.6" />
          </filter>
          <filter id={id("depth")} x="-30%" y="-25%" width="160%" height="170%">
            <feDropShadow
              dx="0"
              dy="12"
              stdDeviation="10"
              floodColor="var(--product-mark-cast)"
              floodOpacity="0.7"
            />
          </filter>

          <clipPath id={id("tile-clip")}>
            <path d={TILE} />
          </clipPath>
          {SLABS.map((s, i) => (
            <clipPath key={`top-clip-${i}`} id={id(`top${i}`)}>
              <path d={s.top} />
            </clipPath>
          ))}
          {SLABS.map((s, i) => (
            <clipPath key={`side-clip-${i}`} id={id(`side${i}`)}>
              <path d={s.top} transform={`translate(0 ${round(s.thick)})`} />
            </clipPath>
          ))}
          {SLABS.map((s, i) => (
            <clipPath key={`slab-clip-${i}`} id={id(`slab${i}`)}>
              <path d={s.top} />
              <path d={s.top} transform={`translate(0 ${round(s.thick)})`} />
            </clipPath>
          ))}
          {SLABS.map((s, i) => (
            <clipPath key={`hole-clip-${i}`} id={id(`hole${i}`)}>
              <path d={s.bore} />
            </clipPath>
          ))}

          {/* Dispersion. Each pane takes the beam apart at a different
              wavelength, so the light it spills and the flare across its bore
              carry that pane's own hue. */}
          {SLABS.map((_, i) => (
            <radialGradient
              key={`spill-${i}`}
              id={id(`spill${i}`)}
              cx="0"
              cy="0"
              r="1"
              gradientTransform="translate(0.5 0.5) scale(0.5)"
            >
              <stop stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.42" />
              <stop offset="0.45" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.13" />
              <stop offset="1" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0" />
            </radialGradient>
          ))}
          {SLABS.map((_, i) => (
            <linearGradient key={`refract-${i}`} id={id(`refract${i}`)} x1="0" y1="0" x2="1" y2="0">
              <stop stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0" />
              <stop offset="0.26" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.62" />
              <stop offset="0.5" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.92" />
              <stop offset="0.74" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.62" />
              <stop offset="1" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0" />
            </linearGradient>
          ))}
          {SLABS.map((_, i) => (
            <linearGradient key={`streak-${i}`} id={id(`streak${i}`)} x1="0" y1="0" x2="1" y2="0">
              <stop stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0" />
              <stop offset="0.3" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.55" />
              <stop offset="0.5" stopColor="var(--product-mark-beam-pale)" stopOpacity="0.95" />
              <stop offset="0.7" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0.55" />
              <stop offset="1" stopColor={`var(--product-mark-spectrum-${i})`} stopOpacity="0" />
            </linearGradient>
          ))}
        </defs>

        <path d={TILE} fill={url("tile")} />
        <g clipPath={url("tile-clip")}>
          <rect x="0" y="0" width={VIEW} height={VIEW} fill={url("halo")} />

          <rect x="0" y="0" width={VIEW} height={VIEW} fill={url("floor")} />
          <path d={BEAM_CONE_BELOW} fill={url("beam-x")} opacity="0.6" filter={url("bloom")} />
          <rect
            x={round(AXIS - GEOM.beamCore / 2)}
            y={round(BEAM_EXIT)}
            width={GEOM.beamCore}
            height={round(VIEW - BEAM_EXIT)}
            fill={url("beam-fade")}
          />

          <g filter={url("depth")}>
            {PAINT_ORDER.map(({ slab: s, index: i, above }) => {
              return (
                <g key={`slab-${i}`}>
                  {/* Light piping: what the pane traps escapes along its rim
                      in that pane's own hue. */}
                  <path
                    d={s.top}
                    fill="none"
                    stroke={`var(--product-mark-spectrum-${i})`}
                    strokeWidth="4"
                    filter={url("bloom")}
                    style={{ strokeOpacity: "var(--product-mark-piping)" }}
                  />
                  <path d={s.top} transform={`translate(0 ${round(s.thick)})`} fill={url("side")} />
                  <g clipPath={url(`side${i}`)}>
                    <path
                      d={s.top}
                      transform={`translate(0 ${round(s.thick)})`}
                      fill="none"
                      stroke={url("side-rim")}
                      strokeWidth="3.4"
                    />
                  </g>
                  <g clipPath={url(`top${i}`)}>
                    <g filter={url("liquid")}>
                      <rect
                        x={round(AXIS - GEOM.beamGlow * 1.8)}
                        y="0"
                        width={round(GEOM.beamGlow * 3.6)}
                        height={VIEW}
                        fill={url(`refract${i}`)}
                        opacity="0.55"
                      />
                    </g>
                  </g>
                  <path d={s.top} fill={url("face")} />
                  {above && (
                    <g clipPath={url(`slab${i}`)}>
                      <path
                        d={above.top}
                        transform={`translate(0 ${round(above.thick + 5)})`}
                        fill="var(--product-mark-cast)"
                        fillOpacity="0.32"
                        filter={url("cast")}
                      />
                    </g>
                  )}
                  <g clipPath={url(`top${i}`)}>
                    <ellipse
                      cx={round(AXIS - s.halfW * 0.44)}
                      cy={round(s.yBack + s.depth * 0.32)}
                      rx={round(s.halfW * 0.36)}
                      ry={round(s.depth * 0.15)}
                      transform={`rotate(-11 ${round(AXIS - s.halfW * 0.44)} ${round(s.yBack + s.depth * 0.32)})`}
                      fill={url("specular")}
                    />
                  </g>
                  <ellipse
                    cx={round(AXIS)}
                    cy={round(s.hole.cy)}
                    rx={round(s.hole.rx * 2.4)}
                    ry={round(s.hole.ry * 3.2)}
                    fill={url(`spill${i}`)}
                  />
                  <g clipPath={url(`top${i}`)}>
                    <path d={s.top} fill="none" stroke={url("bevel")} strokeWidth="7" />
                  </g>
                  <path d={s.top} fill="none" stroke={url("face-rim")} strokeWidth="1.8" />
                  <g clipPath={url(`hole${i}`)}>
                    <rect x="0" y="0" width={VIEW} height={VIEW} fill={url("bore")} />
                    <path
                      d={s.bore}
                      transform={`translate(0 ${round(s.thick)})`}
                      fill="var(--product-mark-bore-deep)"
                    />
                    <rect
                      x={round(AXIS - GEOM.beamGlow)}
                      y="0"
                      width={round(GEOM.beamGlow * 2)}
                      height={VIEW}
                      fill={url("beam-x")}
                    />
                    <rect
                      x={round(AXIS - GEOM.beamCore / 2)}
                      y="0"
                      width={GEOM.beamCore}
                      height={VIEW}
                      fill={url("beam-y")}
                    />
                  </g>
                  <path d={s.bore} fill="none" stroke={url("hole-rim")} strokeWidth="1.6" />
                  <ellipse
                    cx={round(AXIS)}
                    cy={round(s.hole.cy)}
                    rx={round(s.hole.rx * 1.7)}
                    ry={round(s.hole.ry * 2.2)}
                    fill={url("flare")}
                  />
                  {/* The anamorphic streak the bore throws sideways when the
                      beam clears it. */}
                  <rect
                    x={round(AXIS - s.hole.rx * 1.85)}
                    y={round(s.hole.cy - 1.9)}
                    width={round(s.hole.rx * 3.7)}
                    height="2.6"
                    fill={url(`streak${i}`)}
                    filter={url("streak-bloom")}
                  />
                </g>
              );
            })}
          </g>

          <path d={BEAM_CONE_ABOVE} fill={url("beam-x")} opacity="0.55" filter={url("bloom")} />
          <rect
            x={round(AXIS - GEOM.beamCore / 2)}
            y="0"
            width={GEOM.beamCore}
            height={round(BEAM_ENTRY)}
            fill={url("beam-fade")}
          />

          <path d={TILE} fill="none" stroke={url("tile-sheen")} strokeWidth="6" />
        </g>
        <path
          d={TILE}
          fill="none"
          stroke="var(--product-mark-tile-rim)"
          strokeOpacity="0.16"
          strokeWidth="2"
        />
      </svg>
    </span>
  );
}
