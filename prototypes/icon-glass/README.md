# Ocean glass icon — SVG rebuild

A frontend reconstruction of the two concept renders in
`docs/assets/icon-concepts/prisena-ocean-glass-{light,dark}.png`, on the
standalone development route `/icon-glass-prototype.html`.

```bash
bun run prototype:icon-glass
```

**Status: graduated 2026-08-21.** The mark designed here is now the shipped
application icon — see [ADR-0058](../../../docs/decisions/0058-replace-the-beam-mark-with-a-fanned-glass-stack.md)
and [the specification](../../../docs/APP_ICON_SPEC.md).

What graduated is the **geometry and the palette**, and nothing else. None of the
glass below ships: Apple's guidance is that specular highlights, shadows, bevels,
blur and refraction are the system's to draw, and the shipped artwork is four
flat opaque layers macOS renders the material onto. This page stays as the design
record, and as the only way to view the mark outside macOS.

Nothing here is imported by the app, the Tauri bundle, or
`scripts/generate-app-icon.ts`.

## Why it exists

`src-tauri/AppIcon.icon` holds four flat colour layers of about 170 bytes each.
Every bit of glass in the shipped icon — translucency, specular, shadow — is
synthesised by the macOS 26 icon engine at compile time from `icon.json`. That
is the right pipeline for macOS, but it means the repo has no source for the
look, and nothing to show it anywhere else: a web page, a README, a Linux or
Windows build, an About panel.

This prototype rebuilds the look in SVG so it exists as code.

## No `backdrop-filter`

The obvious way to build glass on the web is `backdrop-filter`. It is the wrong
tool here: it is a compositor effect, so it cannot be serialised into an `.svg`
or rasterised by `actool`. An app icon has to leave the browser.

Everything is therefore gradients, strokes, and SVG filter primitives. The
markup rendered on screen is byte-for-byte the artwork the export buttons emit,
including the refraction map, which is inlined as a `data:` URL.

## Two edge styles

Both are drawn side by side — in each appearance panel, and again at every size
in the ladder — because choosing between them is the judgement this page exists
to settle, and the differences below are not ones a reviewer can hold in memory
across a control. They are not two takes on the same target either; they aim at
different ones.

**Concept** is the fit to the 2025 reference render: a dark rim band, a bright
caustic a bevel-depth inside it, a wide blurred decay, a full-face sheen, and a
6-unit rim stroke. Five elements, soft.

**Refined** is the default, and follows macOS 27 (Golden Gate). Apple's
description of what changed is short and specific:

> To establish more depth and separation, we also introduced a darkened edge
> along with brighter specular highlights.

That is **two** elements, and Icon Composer exposes exactly five knobs per layer
— Specular, Blur, Refraction, Translucency, Shadow — with specular alignment
being a single choice of *inside* or *outside* (or automatic, by colour
contrast). The Concept style violates that in two ways at once: it draws a wide
feathered decay, which the HIG explicitly warns against —

> Prefer clearly defined edges in foreground layers... avoid soft and feathered
> edges on foreground layer shapes.

— and it draws *two* bright elements, an inset caustic and a rim stroke, which is
why the plates read as concentric outlines rather than as one lit edge.

Refined therefore: drops the decay entirely, drops the second highlight, narrows
what remains, and buys the depth back through contrast rather than width. Light
resolves to `inside` (the darkened edge already separates the plate from a white
ground); dark resolves to `exterior` (over near-black there is nothing for a
darkened edge to do, so the highlight has to carry the outer boundary too).

Translucency splits the same way, and for the same reason. macOS 27 reduced it
for legibility, but only the light appearance has anything to gain: over
near-black the plates were already reading near-opaque, and pushing further shut
the glass entirely. Dark takes none of the boost and runs 0.76–0.80 instead. The
difference is measurable — the front plate reads `5,51,62` over the background
and `5,67,85` with both other plates behind it, a separation of 28 where an
opaque plate would show 0. At the previous ~0.95 it was about 6.

Measured across a cut through a plate edge, and at 32px:

| | dark trough | specular peak | contrast | transition width | 32px edge contrast |
|---|---|---|---|---|---|
| Concept | 133 | 165 | 32 | ~30px | 49 |
| Refined | 124 | 167 | **43** | **~8px** | **57** |

The simplification is not only cosmetic: it raises boundary contrast at icon
sizes, which is what Apple says the change is for.

Two findings from the same research were deliberately **not** applied, and are
open questions rather than oversights:

- Apple frames refraction as *selective* emphasis, applied per layer. This
  applies it to all three plates, because dropping it from two of them makes
  their edges visibly unlike the third. Doing it Apple's way would also remove
  two of the three nested filter chains, which is the main cost here.
- Apple's system-drawn effects scale with the rendered icon size, and one reading
  says edge widths should be a fraction of each layer's own size. Here `BEVEL` is
  one absolute value shared by all three plates — which is arguably more correct,
  since it models one physical glass thickness, and the plates are within 15% of
  each other in size anyway.

Apple publishes no numbers for any of this: no band widths, no blur radii, no
corner radius. Everything quantitative here is measured off the reference render
or chosen, never sourced.

## How the glass is built

Per plate, inside a clip of its outline:

1. **Refracted, diffused backdrop** — `<use>` of everything painted below this
   plate, run through `feDisplacementMap` and then `feGaussianBlur`. Opaque, so
   it replaces rather than tints.

   The blur is Icon Composer's Blur knob, and it went missing for a while: the
   plates transmitted the backdrop perfectly sharply, which is clear glass, not
   the frosted kind Apple ships. It runs *after* the lensing so the rim's
   compressed slice of backdrop gets diffused too — otherwise you get a sharp
   photo behind a soft frame. Light uses 7 units, dark 2.5: over near-black
   there is little to diffuse, and blurring mostly costs the plates behind
   their crispness.
2. **Body tint** — a vertical gradient. `multiply` in the light appearance,
   `normal` in the dark one.
3. **Absorption band** — the tint again, restricted to the rim.
4. **Caustic band** — the bright band, one bevel depth *inside* the rim.
5. **Decay** — a wide, soft falloff from the caustic into the body.
6. **Sheen** — a top-biased white wash.

Then, outside the clip: a rim stroke, an outer bloom, and a cast shadow.

Each band is a stroke on an inset copy of the outline. A stroke of width `w` on
an outline inset by `d` is exactly the band `[d - w/2, d + w/2]` once the clip
removes the outer half, so there is no second path to keep in sync.

## What measuring the concept changed

Four things were guessed wrong first and corrected against the pixels.

**The plates are tilted, and a first pass squared them up.** They are not a
rigid rotated group either: the front plate sits near-square at -1.9 degrees
while the two behind it fan out at -5.2 and -8.8, like a spread deck. Squaring
them loses that read completely. It also silently oversizes every plate, because
fitting an axis-aligned rect to a tilted plate measures its *rotated bounding
box* — which is how blue first came out 560x700 when the plate is 568x628.

Angles came from maximising image edge energy along the candidate outline over
centre, size, angle and radius. Two traps showed up:

- The optimiser has a second, spurious optimum on the **caustic band**, which is
  also a strong edge but sits a bevel depth inside the true outline. That is what
  first made cyan 592 wide instead of 622.
- Occluded edges cannot be read directly. Blue's bottom is hidden, so its height
  has to come from the exposed bottom-left corner arc: the outline passes through
  (200, 765) and (230, 795), which a 628-tall blue predicts as 767 and 789 and a
  700-tall blue predicts as 803 and 834.

**The bright edge is not on the edge.** A horizontal cut across the blue plate's
left rim reads `200,215,242` (background) → `23,104,253` at 4px in → `140,186,254`
at 20px in → `75,143,251` in the body. The rim is the *darkest* part and the
highlight sits a bevel-depth inside it. Physically that is right: a grazing ray
crosses far more glass than a perpendicular one, so it is absorbed harder, and
the bright band is the caustic off the back face. Putting the highlight on the
rim instead — the standard CSS glass recipe — is what makes a plate read as a
flat sticker.

**Stacked plates multiply — but absorption alone is not enough.** Where all three
overlap, the concept reads `3,114,172`. Source-over of the same three tints
predicts `44,190,198`; multiplying their transmittances predicts `13,140,180`.
Panes absorb, so transmittance multiplies. Over the near-black dark backdrop
there is nothing left to absorb, so that appearance stays source-over.

Pure multiply has one failure it cannot fix, though: it only ever darkens, so it
can never pull what is behind a plate toward that plate's own hue. Laid over the
blue plate, the cyan plate moved the hue by 4 degrees — it disappeared into the
blue across the entire overlap, and only read as cyan where it happened to sit
over the background. Two changes fix it, and both are physical rather than
cosmetic:

- **A scattering term.** Frosted glass does not only absorb; it throws some of
  its own colour forward, which is why it looks milky over dark things. Since
  the plates are frosted (see `backdropBlur`), they need its partner. Each plate
  composites a fraction of its tint source-over on top of the absorbed result.
- **Wider base hues.** Measured, blue and cyan sat 28 degrees apart. They are now
  39 (blue toward indigo, cyan toward true cyan), which is the one place this
  deliberately leaves the reference behind.

Together those take the blue-into-overlap hue shift from 4 degrees to 16 — the
reference render itself shows 17 — while needing less scattering than either
lever alone, so the plates stay glassy rather than turning into paint.

**The light is overhead, not diagonal.** Left edges are dark while top edges
spike bright, so the rim and caustic gradients run mostly vertically.

The concept renders are not internally consistent — the double overlap obeys
neither blend model — so plate bodies are fitted and overlaps are left to fall
where the physics puts them. The cost is visible: the concept's blue-over-cyan
overlap reads hue 200 where this renders 213, so the cyan plate separates from
the blue a little less than it should. Forcing that region right by switching to
source-over takes the whole-icon error from 15.8 to 25.3, so it stays.

**The corners are circles.** Fitting `|u/r|^n + |v/r|^n = 1` to the outer mask
gives a mean residual of 0.003 at n=2 against 0.069 at n=4, and the plate corners
agree. An earlier pass used superellipse corners on the theory that a circular
arc meeting a straight edge leaves a curvature discontinuity a lit rim would
reveal. True in the abstract, but not what this artwork does — so the exponent
stays a parameter, defaulted to what was measured.

## Verification

The loop is closed numerically, not by eye. The render is serialised, rasterised
at 1024, and compared against the concept patch by patch and as a whole-image
mean absolute difference. That number is what arbitrates the judgement calls
above; it currently sits at 15.8/255 for the light appearance and 21.5 for dark,
with the residual spread diffusely across the plate bodies rather than
concentrated at any edge — which is what "the shading model is approximate but
the geometry is right" looks like.

## Refraction

`feDisplacementMap` offsets each pixel by `scale * (channel - 0.5)`. The map
encodes the outward surface normal, faded to zero across the bevel, so the flat
interior stays a pixel copy of what is behind it and only the rim lenses. The
map is generated once per plate geometry from a signed distance field and cached
across instances.

The default amplitude is deliberately small. Push the slider to see it working;
past ~25px the plates start to look melted rather than glazed.

## Known limits

- `mix-blend-mode` on the tint is CSS, not a filter primitive. Browsers honour it
  in a standalone `.svg`, but `librsvg` and some other rasterisers do not. If the
  export ever needs to go through a non-browser rasteriser, that layer has to
  become an `feBlend`.
- The size ladder renders without refraction on purpose: below 128px the peak
  displacement is sub-pixel, but each instance would still re-rasterise the whole
  backdrop through a filter chain.
- Nested `<use>` plus filters is genuinely expensive. Three plates is fine; this
  approach would not scale to a dozen.
- Not wired into `bun run icon`, and deliberately so. The shipped icon is four
  flat layers plus `icon.json`; the glass is macOS's. Feeding this renderer's
  output into it would mean baking specular, shadow and blur into artwork, which
  is exactly what ADR-0047 exists to stop. Geometry and palette were carried
  across by hand, so the two copies can drift — the acceptance gate pins the
  shipped one, not this one.
