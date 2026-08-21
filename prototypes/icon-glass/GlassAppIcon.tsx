// The Prisena ocean-glass icon, rendered entirely in SVG.
//
// Why not `backdrop-filter`? Because an app icon has to leave the browser. A
// compositor-only effect cannot be serialised into an .svg or rasterised by
// `actool`. Every layer here is a gradient, a stroke, or a filter primitive, so
// the same markup that renders in the preview is the artwork we export.
//
// The layer recipe per plate follows Icon Composer's own vocabulary — a
// translucent body, a specular rim, a cast shadow — with the refraction pass
// that Apple's engine does natively rebuilt from `feDisplacementMap`.

import { useId, useMemo, type CSSProperties, type Ref } from "react";
import {
  BEVEL,
  CANVAS,
  BACKGROUND_RADIUS,
  appearanceById,
  edgeStyleById,
  type AppearanceSpec,
  type EdgeStyle,
  type EdgeStyleId,
  type PlateSpec,
} from "./iconSpec";
import { createRefractionMap } from "./refractionMap";
import { insetRect, squirclePath, type SquircleRect } from "./squircle";

/** Depth of the cast shadow under each plate, in user units. */
const SHADOW_OFFSET = 14;
const SHADOW_BLUR = 22;

export interface GlassAppIconProps {
  readonly appearance: AppearanceSpec["id"];
  readonly size: number;
  /** Edge lensing through `feDisplacementMap`. Off falls back to flat glass. */
  readonly refraction?: boolean;
  /** Peak refraction offset amplitude, in user units. */
  readonly refractionScale?: number;
  /** Clip to the macOS icon squircle. Off shows the plates unmasked. */
  readonly masked?: boolean;
  /** How much structure the glass edge carries. */
  readonly edgeStyle?: EdgeStyleId;
  readonly svgRef?: Ref<SVGSVGElement>;
  readonly className?: string;
  readonly style?: CSSProperties;
  readonly title?: string;
}

/**
 * Maps depend only on plate geometry, never on appearance or size, so one cache
 * serves every instance on the page. Building three 384px maps costs ~400k
 * pixel evaluations; doing it per icon in a size ladder would be visible.
 */
const mapCache = new Map<string, string>();

function refractionMapFor(rect: SquircleRect): string {
  const key = `${rect.width}x${rect.height}r${rect.radius}b${BEVEL}`;
  const cached = mapCache.get(key);
  if (cached !== undefined) return cached;
  const url = createRefractionMap({
    width: rect.width,
    height: rect.height,
    radius: rect.radius,
    bevel: BEVEL,
  });
  mapCache.set(key, url);
  return url;
}

interface PlateGeometry {
  readonly spec: PlateSpec;
  readonly path: string;
  /** Centreline of the bright caustic band, one bevel depth inside the rim. */
  readonly causticPath: string;
  /** Centreline of the slow falloff from the caustic to the body. */
  readonly decayPath: string;
  readonly mapUrl: string;
  /** Global frame -> this plate's own frame, where it is axis-aligned. */
  readonly rotate: string;
  /** The inverse, for content that must stay level while the plate tilts. */
  readonly unrotate: string;
  /** Straight-down in the global frame, expressed in the plate's frame. */
  readonly shadowShift: string;
}

function usePlateGeometry(plates: readonly PlateSpec[], edge: EdgeStyle): PlateGeometry[] {
  return useMemo(
    () =>
      plates.map((spec) => {
        const pivotX = spec.rect.x + spec.rect.width / 2;
        const pivotY = spec.rect.y + spec.rect.height / 2;
        const pivot = `${pivotX} ${pivotY}`;
        const radians = (spec.rotationDeg * Math.PI) / 180;
        return {
          spec,
          path: squirclePath(spec.rect),
          causticPath: squirclePath(insetRect(spec.rect, BEVEL * edge.specularInset)),
          decayPath: squirclePath(insetRect(spec.rect, BEVEL * 1.6)),
          mapUrl: refractionMapFor(spec.rect),
          rotate: `rotate(${spec.rotationDeg} ${pivot})`,
          unrotate: `rotate(${-spec.rotationDeg} ${pivot})`,
          shadowShift: `translate(${(SHADOW_OFFSET * Math.sin(radians)).toFixed(2)} ${(
            SHADOW_OFFSET * Math.cos(radians)
          ).toFixed(2)})`,
        };
      }),
    [plates, edge],
  );
}

export function GlassAppIcon({
  appearance,
  size,
  refraction = true,
  refractionScale = 34,
  masked = true,
  edgeStyle = "refined",
  svgRef,
  className,
  style,
  title,
}: GlassAppIconProps) {
  const spec = appearanceById(appearance);
  const edge = edgeStyleById(edgeStyle);
  const plates = usePlateGeometry(spec.plates, edge);

  // useId returns colon-delimited tokens that are not valid CSS identifiers
  // inside url(#...), so strip them before building fragment references.
  const uid = `pgi-${useId().replace(/:/g, "")}`;
  const ref = (name: string) => `url(#${uid}-${name})`;
  const backgroundPath = squirclePath({
    x: 0,
    y: 0,
    width: CANVAS,
    height: CANVAS,
    radius: BACKGROUND_RADIUS,
  });

  return (
    <svg
      ref={svgRef}
      xmlns="http://www.w3.org/2000/svg"
      viewBox={`0 0 ${CANVAS} ${CANVAS}`}
      width={size}
      height={size}
      className={className}
      style={style}
      role={title ? "img" : "presentation"}
      aria-label={title}
    >
      <defs>
        <linearGradient id={`${uid}-backdrop`} x1="0" y1="0" x2="0.35" y2="1">
          <stop offset="0" stopColor={spec.backgroundFrom} />
          <stop offset="1" stopColor={spec.backgroundTo} />
        </linearGradient>
        <radialGradient id={`${uid}-bloom`} cx="0.3" cy="0.2" r="0.85">
          <stop offset="0" stopColor={spec.backgroundBloom} stopOpacity={spec.backgroundBloomOpacity} />
          <stop offset="0.65" stopColor={spec.backgroundBloom} stopOpacity={0} />
        </radialGradient>
        <linearGradient id={`${uid}-canvas-bevel`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#FFFFFF" stopOpacity={spec.id === "dark" ? 0.16 : 0.9} />
          <stop offset="0.45" stopColor="#FFFFFF" stopOpacity={0} />
          <stop offset="1" stopColor="#FFFFFF" stopOpacity={spec.id === "dark" ? 0.08 : 0.35} />
        </linearGradient>

        {plates.map(({ spec: plate, mapUrl }, index) => (
          <PlateDefs
            key={plate.id}
            uid={uid}
            index={index}
            plate={plate}
            mapUrl={mapUrl}
            refractionScale={refractionScale}
            edge={edge}
            appearance={spec}
            refraction={refraction}
          />
        ))}

        <clipPath id={`${uid}-canvas-clip`}>
          <path d={backgroundPath} />
        </clipPath>

        {/* The opaque stack every plate refracts. Painted, not composited. */}
        <g id={`${uid}-backdrop-layer`}>
          <rect width={CANVAS} height={CANVAS} fill={ref("backdrop")} />
          <rect width={CANVAS} height={CANVAS} fill={ref("bloom")} />
        </g>

        {plates.map((geometry, index) => (
          <g id={`${uid}-plate-${index}`} key={geometry.spec.id}>
            <Plate
              uid={uid}
              index={index}
              geometry={geometry}
              appearance={spec}
              edge={edge}
              refraction={refraction}
            />
          </g>
        ))}

        {plates.map((geometry, index) => (
          <g id={`${uid}-below-${index}`} key={`below-${geometry.spec.id}`}>
            <use href={`#${uid}-backdrop-layer`} />
            {plates.slice(0, index).map((lower, lowerIndex) => (
              <use key={lower.spec.id} href={`#${uid}-plate-${lowerIndex}`} />
            ))}
          </g>
        ))}
      </defs>

      <g clipPath={masked ? `url(#${uid}-canvas-clip)` : undefined}>
        <use href={`#${uid}-backdrop-layer`} />
        {plates.map((geometry, index) => (
          <use key={geometry.spec.id} href={`#${uid}-plate-${index}`} />
        ))}
      </g>
      {masked ? (
        <path
          d={backgroundPath}
          fill="none"
          stroke={ref("canvas-bevel")}
          strokeWidth={3}
        />
      ) : null}
    </svg>
  );
}

interface PlateDefsProps {
  readonly uid: string;
  readonly index: number;
  readonly plate: PlateSpec;
  readonly mapUrl: string;
  readonly refractionScale: number;
  readonly edge: EdgeStyle;
  readonly appearance: AppearanceSpec;
  readonly refraction: boolean;
}

function PlateDefs({
  uid,
  index,
  plate,
  mapUrl,
  refractionScale,
  edge,
  appearance,
  refraction,
}: PlateDefsProps) {
  const { rect } = plate;
  return (
    <>
      <clipPath id={`${uid}-clip-${index}`}>
        <path d={squirclePath(rect)} />
      </clipPath>

      <linearGradient id={`${uid}-tint-${index}`} x1="0.15" y1="0" x2="0.4" y2="1">
        <stop offset="0" stopColor={plate.tintFrom} />
        <stop offset="1" stopColor={plate.tintTo} />
      </linearGradient>

      {/* Rim and caustic share one light direction. The concept's left edges are
          dark while its top edges spike bright, so the source is overhead and
          these gradients run mostly vertically. The weaker return toward the
          bottom is the back rim — glass catches light there too, and dropping it
          reads as plastic. */}
      <linearGradient id={`${uid}-bevel-${index}`} x1="0.2" y1="0" x2="0.6" y2="1">
        <stop offset="0" stopColor={plate.bevelLit} stopOpacity="1" />
        <stop offset="0.22" stopColor={plate.bevelLit} stopOpacity="0.42" />
        <stop offset="0.55" stopColor={plate.bevelBack} stopOpacity="0.08" />
        <stop offset="0.85" stopColor={plate.bevelBack} stopOpacity="0.45" />
        <stop offset="1" stopColor={plate.bevelBack} stopOpacity="0.85" />
      </linearGradient>

      <linearGradient id={`${uid}-rim-${index}`} x1="0.3" y1="0" x2="0.7" y2="1">
        <stop offset="0" stopColor={plate.rimLit} />
        <stop offset="0.35" stopColor={plate.rimLit} stopOpacity="0.5" />
        <stop offset="1" stopColor={plate.rimShade} />
      </linearGradient>

      {/* Sheen runs mostly top-to-bottom, not corner-to-corner: sampling the
          concept down each plate shows the lift is vertical, and the blue plate
          barely has one at all. */}
      <linearGradient id={`${uid}-sheen-${index}`} x1="0.25" y1="0" x2="0.55" y2="1">
        <stop offset="0" stopColor="#FFFFFF" stopOpacity={plate.sheenOpacity * edge.sheenScale} />
        <stop
          offset="0.3"
          stopColor="#FFFFFF"
          stopOpacity={plate.sheenOpacity * edge.sheenScale * 0.42}
        />
        <stop offset="0.62" stopColor="#FFFFFF" stopOpacity="0" />
      </linearGradient>

      <filter
        id={`${uid}-refract-${index}`}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        x="0"
        y="0"
        width={CANVAS}
        height={CANVAS}
        colorInterpolationFilters="sRGB"
      >
        {refraction ? (
          <feImage
            href={mapUrl}
            x={rect.x}
            y={rect.y}
            width={rect.width}
            height={rect.height}
            preserveAspectRatio="none"
            result="map"
          />
        ) : null}
        {/* Encoded amplitude is +/-0.5 around neutral, so the peak pixel offset
            is scale/2. Positive scale samples outward: the rim shows a
            compressed slice of what sits just beyond it. */}
        {refraction ? (
          <feDisplacementMap
            in="SourceGraphic"
            in2="map"
            xChannelSelector="R"
            yChannelSelector="G"
            scale={refractionScale}
          />
        ) : null}
        {/* Icon Composer's Blur: how much the glass diffuses what it transmits.
            Applied after the lensing, so the rim's compressed slice of backdrop
            gets diffused too, which is what stops frosted glass from looking
            like a sharp photo behind a soft frame. */}
        {appearance.backdropBlur > 0 ? (
          <feGaussianBlur stdDeviation={appearance.backdropBlur} />
        ) : null}
      </filter>

      <filter
        id={`${uid}-soften-${index}`}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        x={rect.x - BEVEL * 6}
        y={rect.y - BEVEL * 6}
        width={rect.width + BEVEL * 12}
        height={rect.height + BEVEL * 12}
      >
        <feGaussianBlur stdDeviation={BEVEL * 0.5} />
      </filter>

      <filter
        id={`${uid}-soften-tight-${index}`}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        x={rect.x - BEVEL * 3}
        y={rect.y - BEVEL * 3}
        width={rect.width + BEVEL * 6}
        height={rect.height + BEVEL * 6}
      >
        <feGaussianBlur stdDeviation={Math.max(0.01, BEVEL * edge.specularBlur)} />
      </filter>

      <filter
        id={`${uid}-shadow-${index}`}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        x={rect.x - SHADOW_BLUR * 4}
        y={rect.y - SHADOW_BLUR * 4}
        width={rect.width + SHADOW_BLUR * 8}
        height={rect.height + SHADOW_BLUR * 8}
      >
        <feGaussianBlur stdDeviation={SHADOW_BLUR} />
      </filter>

      <filter
        id={`${uid}-glow-${index}`}
        filterUnits="userSpaceOnUse"
        primitiveUnits="userSpaceOnUse"
        x={rect.x - 90}
        y={rect.y - 90}
        width={rect.width + 180}
        height={rect.height + 180}
      >
        <feGaussianBlur stdDeviation="18" />
      </filter>
    </>
  );
}

interface PlateProps {
  readonly uid: string;
  readonly index: number;
  readonly geometry: PlateGeometry;
  readonly appearance: AppearanceSpec;
  readonly edge: EdgeStyle;
  readonly refraction: boolean;
}

function Plate({ uid, index, geometry, appearance, edge, refraction }: PlateProps) {
  const { spec: plate, path, causticPath, decayPath } = geometry;
  const ref = (name: string) => `url(#${uid}-${name}-${index})`;
  const dark = appearance.id === "dark";
  const specular = dark ? edge.specularDark : edge.specular;
  const rimWidth = dark ? edge.rimWidthDark : edge.rimWidth;

  // Everything below is authored in the plate's own frame, where the plate is a
  // plain axis-aligned rect. Rotating here rather than baking the tilt into the
  // path data keeps the clip, the filter regions and the refraction map aligned
  // with the plate's edges, which is the only frame they are meaningful in.
  return (
    <g transform={geometry.rotate}>
      {/* Cast shadow. Drawn before the body so the plate's own opaque backdrop
          covers it; only the part spilling past the rim survives. The shift is
          pre-rotated so the shadow still falls straight down on screen. */}
      <g filter={ref("shadow")} transform={geometry.shadowShift}>
        <path d={path} fill={appearance.shadowColor} opacity={appearance.shadowOpacity} />
      </g>

      {/* Outer bloom. Carries the dark appearance, where the rim is the icon. */}
      <g filter={ref("glow")}>
        <path
          d={path}
          fill="none"
          stroke={plate.glow}
          strokeWidth={12}
          opacity={plate.glowOpacity * edge.glowScale}
        />
      </g>

      {/* `isolation: isolate` keeps the tint's multiply confined to this plate's
          own refracted backdrop instead of letting it reach the page behind. */}
      <g clipPath={`url(#${uid}-clip-${index})`} style={{ isolation: "isolate" }}>
        {/* Refracted backdrop. Opaque, so it replaces rather than tints what is
            underneath — the interior is a pixel copy, the rim is lensed.

            The inner counter-rotation matters: the filter has to run in the
            plate's frame so the displacement map lines up with its edges, but
            the backdrop it distorts belongs to the global frame. Without the
            undo, every plate would refract a tilted copy of the icon. */}
        <g
          filter={refraction || appearance.backdropBlur > 0 ? ref("refract") : undefined}
        >
          <g transform={geometry.unrotate}>
            <use href={`#${uid}-below-${index}`} />
          </g>
        </g>

        {/* Absorption: what the glass takes out of the light passing through. */}
        <path
          d={path}
          fill={ref("tint")}
          opacity={Math.min(
            1,
            plate.tintOpacity + (dark ? edge.opacityBoostDark : edge.opacityBoost),
          )}
          style={{ mixBlendMode: appearance.tintBlend }}
        />
        {/* Scattering: what the frosted surface throws forward. Without this the
            plate can only ever darken what is behind it, so a plate over a
            similarly-coloured plate vanishes into it. */}
        {appearance.scatter > 0 ? (
          <path d={path} fill={ref("tint")} opacity={appearance.scatter} />
        ) : null}

        {/* Darkened edge, then the specular just inside it. Stroking the plate
            outline puts half of each stroke outside the shape where the clip
            removes it, so a stroke of width w on an outline inset by d is
            exactly the band [d - w/2, d + w/2].

            The dark-outside-bright-inside order is the whole trick. Putting the
            highlight on the rim itself — the usual CSS glass recipe — is what
            makes a plate read as a flat sticker. */}
        <path
          d={path}
          fill="none"
          stroke={ref("tint")}
          strokeWidth={BEVEL * edge.darkenWidth}
          opacity={Math.min(1, appearance.absorptionOpacity * edge.contrastScale)}
          style={{ mixBlendMode: appearance.tintBlend }}
        />
        {specular !== "outside" ? (
          <path
            d={causticPath}
            fill="none"
            stroke={ref("bevel")}
            strokeWidth={BEVEL * edge.specularWidth}
            opacity={Math.min(1, plate.bevelOpacity * edge.contrastScale)}
            filter={ref("soften-tight")}
          />
        ) : null}
        {edge.decayScale > 0 ? (
          <path
            d={decayPath}
            fill="none"
            stroke={ref("bevel")}
            strokeWidth={BEVEL * 1.6}
            opacity={plate.bevelOpacity * appearance.decayOpacity * edge.decayScale}
            filter={ref("soften")}
          />
        ) : null}

        <path d={path} fill={ref("sheen")} />
      </g>

      {/* One highlight, not two. Apple's model is a specular that sits either
          inside or outside the outline; `exterior` is the option that straddles
          it. Drawing an inset caustic AND a rim stroke gives two concentric
          outlines, which is what the Refined style exists to stop doing. */}
      {specular !== "inside" && rimWidth > 0 ? (
        <path d={path} fill="none" stroke={ref("rim")} strokeWidth={rimWidth} />
      ) : null}
    </g>
  );
}
