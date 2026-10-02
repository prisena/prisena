# Application Icon Specification

**Status: implemented 2026-08-21; front plate recalibrated 2026-09-26 for the
Xcode 27 rendition engine (see [Accepted weakness](#accepted-weakness)).** The
tracked Icon Composer document under `src-tauri/AppIcon.icon/` is the design
source and the executable acceptance gate lives in
`tests/app-icon-generation.test.ts`.

This replaces the beam-and-panes mark. [ADR-0058](decisions/0058-replace-the-beam-mark-with-a-fanned-glass-stack.md)
records why, and the platform contract it inherits unchanged from
[ADR-0047](decisions/0047-realign-the-app-icon-with-the-macos-icon-contract.md).

## The platform contract

From Apple's [App icons](https://developer.apple.com/design/human-interface-guidelines/app-icons)
guidance, unchanged between macOS 26 and 27.

- Layout is 1024 × 1024, square, **full-bleed**. The system applies the
  enclosure; artwork never draws its own and is never pre-masked.
- Artwork layers are **flat and opaque**. Specular highlights, shadows, blur,
  and refraction belong to the system.
- **At most four layer groups.**
- Appearances are authored as `default` and `dark`; the system derives clear
  light, clear dark, tinted light, and tinted dark.

## Composition

Three glass plates stacked front to back, overlapping heavily, each tilted a
little further than the one in front of it — a fanned deck rather than a
concentric target.

The plates overlap so that they read as glass rather than as cards: glass only
reads as glass when something is visible through it. Each plate's outline stays
legible where it crosses the plate behind it, and that crossing is the evidence.

The fan is the composition. Three untilted plates read as a target; three plates
sharing one tilt read as a rotated rectangle. Only differing tilts read as a
stack of separate sheets.

### Geometry

Canvas 1024 × 1024. Plates are rounded rectangles, rotated about their own
centres. Rotation is negative, meaning counter-clockwise on screen.

| Plate | Centre | Size | Radius | Rotation |
| --- | --- | --- | --- | --- |
| 1 (back) | 421, 462 | 568 × 628 | 115 | −8.8° |
| 2 (middle) | 566, 553 | 622 × 643 | 126 | −5.2° |
| 3 (front) | 663, 652 | 542 × 450 | 108 | −1.85° |

These were measured off the concept renders in `docs/assets/icon-concepts/`
rather than chosen, by maximising image edge energy along a candidate outline
over centre, size, angle and radius. Two traps are worth knowing about, because
both produced plausible wrong answers:

- **The caustic band is a second optimum.** The bright band a bevel-depth inside
  a plate's rim is also a strong edge, and a fit will settle on it. That is how
  plate 2 first came out 592 wide instead of 622.
- **An axis-aligned fit measures the rotated bounding box, not the plate.** It is
  how plate 1 first came out 560 × 700 rather than 568 × 628.

Corners are circular, not superellipse. Fitting `|u/r|ⁿ + |v/r|ⁿ = 1` to the
concept gives a mean residual of 0.003 at n=2 against 0.069 at n=4.

## Layers

Four groups, declared **front to back**. Declaration order is front-to-back: the
first entry is painted on top, and a full-bleed background listed first hides
everything above it, silently and with no diagnostic.

| # | Group | Material |
| --- | --- | --- |
| 1 | `plate 3` | glass, translucency 0.52 |
| 2 | `plate 2` | glass, translucency 0.72 |
| 3 | `plate 1` | glass, translucency 0.62 |
| 4 | `ground` | no material |

Glass groups set `specular: true` and `shadow: {kind: neutral, opacity: 0.5}`.
The fourth sets `specular: false`, translucency disabled, shadow opacity 0.

`specular` is authored in its **boolean** form. The Icon Composer 2 enum form
(`"automatic"`, `"inside"`, `"outside"`) crashes the `actool` shipped with
Xcode 26.4 with an uncaught exception reported only as "the data couldn't be
read", with no indication of the offending key.

**The translucency values are not a ramp, and should not be tidied into one.**
Each is set for the job that plate does. Plate 1 sits on bare ground, and above
about 0.7 the system's translucency ramp fades its lower half to near the ground
colour and the blue stops existing below the midline. Plate 3 sits on plate 2,
and it is the front plate: at 0.82 it was so transparent that its own outline
measured 0.06 against a 0.10 requirement, and under the Xcode 27 rendition
engine 0.62 failed the same way. It is now 0.52, together with a darker Default
fill: 0.52 alone still measures 0.092 (see Accepted weakness). Plate 2 can
afford more because it has plate 1 beneath it to tint.

That system translucency ramp is worth stating outright, because it makes
measurements taken near the top of a plate misleading: it fades a layer toward
transparent going **down** the layer. Transmission measured at a plate's top
edge reads about 11 units of colour distance and about 55 near its bottom.

## Appearances

`default` and `dark` are both authored, as two artworks per group swapped by
`opacity-specializations` on `appearance: "dark"`. Geometry is identical between
them; only fills differ, and the gate asserts that.

The Default ground is light. Under ADR-0047 it could not be — a near-white beam
needed headroom above the ground, which pinned the ground near `#A8C0CC` and left
the light appearance measurably weak at 32pt. With no beam there is nothing that
has to out-shine the ground, so the constraint is gone.

## Palette

Colours are hardcoded in the layer SVGs.

| Element | Default | Dark |
| --- | --- | --- |
| Ground | `#DCE5EE` | `#060B14` |
| Plate 1 | `#2A50D8` | `#1B3690` |
| Plate 2 | `#3FCFE4` | `#16A0D8` |
| Plate 3 | `#1D968A` | `#0C7B74` |

**The plates form a luminance ladder, and that is the load-bearing property.**
Tinted and clear renditions are derived from luminance alone, so hue does no work
in four of the six renditions. Back to front by z, but ordered by luminance, the
ladder runs plate 1 → plate 3 → plate 2:

| | Plate 1 | Plate 3 | Plate 2 |
| --- | --- | --- | --- |
| Default | 0.112 | 0.239 | 0.513 |
| Dark | 0.049 | 0.155 | 0.303 |

An earlier palette put plates 2 and 3 within **0.006** of each other in dark. It
looked correct in Default and Dark and lost the front plate in all four derived
renditions. The gate asserts each step at ≥ 0.08.

Only the **Default** artwork feeds the four derived renditions: changing a Dark
fill moves the Dark rendition and nothing else, as measured with Xcode 27's
`ictool`. Plate 3's Default fill therefore carries the front-plate outline in
every Clear and Tinted rendition, and was darkened from `#21A79A` (0.303) to
`#1D968A` (0.239) on 2026-09-26 for that reason. Its Dark fill was left alone.

## Source and build

Unchanged from ADR-0047 and reproduced here because it is easy to erode:

- `src-tauri/AppIcon.icon/` — `icon.json` plus `Assets/*.svg` — is **tracked
  source**, edited directly or through Icon Composer, which opens the format.
  Nothing generates it.
- `src-tauri/icons/` stays **entirely ignored**. No un-ignored subpath.
- `bun run icon` compiles the tracked document with `actool`, then derives
  `AppIcon.png` from the compiled ICNS using `sips`. It publishes `Assets.car`,
  `AppIcon.icns`, and `AppIcon.png` under `src-tauri/icons/`, preserving existing
  files when their bytes match, and removes the old generated icon outputs.
- Tauri's `beforeBuildCommand` runs `bun run icon` before the release Worker,
  frontend and Host build. The current CLI/sidecar lifecycle follows
  [ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md) and
  [Build](BUILD.md); the Application Build Plan and its disabled-bundler route
  are historical. The development hook builds the Worker and starts Vite;
  `bun run icon` explicitly refreshes generated icon assets for development.
- `bundle.icon` names `icons/AppIcon.icns` and `icons/AppIcon.png` explicitly.
  Tauri uses the ICNS as its macOS development app icon and the PNG as its
  default window icon. Application assembly copies only the ICNS and CAR
  resources into `Prisena.app`.
- The native build script tracks both generated icon files as Cargo inputs,
  so an artwork change refreshes Tauri's cached context on the next build.
- `--minimum-deployment-target` is `26.0`.

`actool` matches the document by filename: compiling a document not named
`AppIcon.icon` while passing `--app-icon AppIcon` exits 0 and emits only the
partial `Info.plist`, with no `Assets.car` and no error.

## Acceptance

`ictool` exports every rendition offline, so structural failure is caught by
machine and taste stays with the user. Every assertion below was replayed against
a deliberate regression and confirmed to fail it.

1. **Artefacts exist.** `Assets.car`, `AppIcon.icns`, and `AppIcon.png` are present and
   non-empty. Never trust `actool`'s exit code.
2. **Four groups, front to back**, with the declared specular and translucency
   values.
3. **Flat opaque source.** No filter, gradient, or mask element; no `opacity` or
   `filter` attribute. Dark and Default artwork identical once fills are
   stripped.
4. **The fan survives.** Every plate carries a negative rotation, magnitude
   increases front to back, and the spread between front and back plate is ≥ 5°.
5. **The luminance ladder holds**, ≥ 0.08 per step, in both authored appearances.
6. **Every plate outline is visible**, ≥ 0.10 Weber, in all six renditions at
   both 256px and 32px. Plate 1's outline is measured against bare ground; plates
   2 and 3 are measured against the plate they cross, because that is the only
   place their outline exists.
7. **Default versus Dark** mean-luminance separation ≥ 3%. This design measures
   0.85.

Where a threshold here and the test disagree, **the test is authoritative** —
it is the executable copy.

This gate is not composition-agnostic, and should not be. It knows there are
three plates, that they are fanned, and where each one's outline crosses the next.

### Sampling

Sample points are the point of maximum clearance from every plate boundary within
their coverage class, so a patch stays pure.

| Region | Point | Clearance |
| --- | --- | --- |
| bare ground | 120, 908 | 162px |
| plate 1 alone | 190, 272 | 76px |
| plate 2 alone | 774, 336 | 84px |
| plates 1+2 | 358, 366 | 115px |
| plates 2+3 | 794, 748 | 95px |

Plate 3's exclusive region is deliberately absent. Its widest clearance is 27px —
the front plate is mostly covered by nothing, but it covers almost everything, so
what it has is outline, not area.

## Accepted weakness

**The front-plate outline in the derived light renditions is the tightest cell in
the gate.** ClearLight is a low-contrast rendition by construction, and the front
plate is the one with the least exclusive area and the smallest tilt difference
from its neighbour. Every other outline has a wide margin.

### Xcode 27 recalibration (2026-09-26)

The artwork was unchanged from 2026-08-21 to 2026-09-25. With Xcode 27.0
(27A266a, Icon Composer 27.0 build 129) on macOS 27.0, the same document measured
0.070 for ClearLight's front-plate outline at 256px, and the front-plate outline
also fell below 0.10 in ClearLight 32px (0.057), TintedLight (0.085, 0.068) and
TintedDark (0.093, 0.088). Default, Dark and every plate 1 and plate 2 outline
were unaffected. The derived-rendition engine changed, not the source.

Two levers move that cell. Lowering plate 3's translucency alone needs about
0.40 to clear 0.12 at 32px, and roughly halves how much of plate 1 shows through
the front plate, which is the property that makes the mark read as glass.
Darkening plate 3's Default fill alone runs into the luminance ladder's 0.08
floor before it gets a margin. Together, the Default fill `#1D968A` and
translucency 0.52 give the front-plate outline 0.139 at worst, keep the plate 1
→ plate 3 ladder step at 0.127, and keep the Default appearance's plate 1
transmission through the front plate where it was (Weber 0.244 between the
plates 1+2+3 and plates 2+3 sample points, previously 0.250).

Every outline under Xcode 27, Weber separation, front plate first:

| Rendition | Plate 3, 256px | Plate 3, 32px | Plate 2, 256 / 32 | Plate 1, 256 / 32 |
| --- | --- | --- | --- | --- |
| Default | 0.352 | 0.341 | 0.748 / 0.736 | 0.841 / 0.839 |
| Dark | 0.572 | 0.570 | 0.843 / 0.838 | 0.930 / 0.902 |
| ClearLight | **0.153** | **0.139** | 0.387 / 0.368 | 0.527 / 0.521 |
| ClearDark | 0.272 | 0.246 | 0.635 / 0.608 | 0.773 / 0.761 |
| TintedLight | 0.185 | 0.168 | 0.452 / 0.431 | 0.600 / 0.593 |
| TintedDark | 0.208 | 0.205 | 0.509 / 0.505 | 0.662 / 0.680 |

Exchange rate of the worst front-plate outline, Xcode 27, over both sizes:

| Plate 3 Default fill | Translucency | Worst outline |
| --- | --- | --- |
| `#21A79A` | 0.62 | 0.057 |
| `#21A79A` | 0.52 | 0.092 |
| `#21A79A` | 0.42 | 0.123 |
| `#21A79A` | 0.32 | 0.150 |
| `#1D968A` | 0.62 | 0.097 |
| **`#1D968A`** | **0.52** | **0.139** |
| `#1B9085` | 0.57 | 0.132 |

### Original calibration (Xcode 26.4, Icon Composer 1.4)

Recorded for history. With the original fill `#21A79A`, ClearLight's front
plate measured 0.11 at 256px and 0.13 at 32px at translucency 0.62, which was
chosen as the point where the outline cleared the threshold and transmission was
still visible:

| Plate 3 translucency | Worst outline, 256px | Worst outline, 32px |
| --- | --- | --- |
| 0.82 | 0.06 | 0.09 |
| 0.72 | 0.09 | 0.11 |
| 0.62 | 0.11 | 0.13 |
| 0.52 | 0.14 | 0.15 |

A future toolchain can move these numbers again without any source change. When
the outline gate fails with unchanged artwork, re-measure every cell before
choosing a lever, and prefer one that preserves transmission.

## Deliberately not

- **Baking the glass.** The mark was prototyped as a full SVG glass renderer —
  edge refraction through `feDisplacementMap`, a measured dark-rim-then-caustic
  edge profile, frosting, forward scattering. None of it ships. Apple's guidance
  is that the system draws specular, shadow, bevel, blur and glow, and ADR-0047
  exists because a previous icon drew them itself. The independent renderer was
  retired from the working tree on 2026-09-22; its [design record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/icon-glass/README.md)
  and [SVG renderer source](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/icon-glass/GlassAppIcon.tsx)
  remain in Git history. The native App Icon source and build contract above
  continue to own the shipped artwork.
- **A superellipse corner.** Better in the abstract — a circular arc meeting a
  straight edge leaves a curvature discontinuity a lit rim reveals — but not what
  the artwork does, and measurably so.
- **One shared tilt.** Reads as a rotated rectangle, not a stack.
- **A monotonic translucency ramp.** Tidier, and it breaks both end plates. See
  Layers.
- **Sampling exclusive regions.** Correct for the previous side-by-side
  composition and wrong for this one.
