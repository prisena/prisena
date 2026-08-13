# Application Icon Specification

**Status: proposed. Not implemented.** The shipped icon is still generated from
`src/components/PrisenaMark.tsx` by `scripts/generate-app-icon.ts` and does not
satisfy this specification. This document describes what to build; nothing here
describes current behaviour.

This is the consolidated output of the icon-realignment stretch on the brand map
([GitHub issue #1](https://github.com/prisena/prisena/issues/1)). It holds what
is true now. The reasoning, the measurements, and the rejected alternatives stay
in the tickets linked at the end — including answers that were later superseded.

## Why the shipped icon fails

Rendered through `ictool`, the shipped icon shows the system enclosure wrapped
around the artwork's own tile, and its beam disappears entirely in the
mono-derived tinted and clear renditions. It draws its own enclosure, bakes
shadow, bloom, and specular highlights into the artwork, switches two flat
full-artwork layers by opacity instead of stacking real layers, and explicitly
disables the system material it should be relying on.

## The platform contract

From Apple's [App icons](https://developer.apple.com/design/human-interface-guidelines/app-icons)
guidance, unchanged between macOS 26 and 27. See
[`macos-27-icon-contract.md`](research/macos-27-icon-contract.md) for what does
differ between the two releases and what was verified locally.

- Layout is 1024 × 1024, square, **full-bleed**. The system applies the
  enclosure; artwork never draws its own and is never pre-masked.
- Artwork layers are **flat and opaque**. Specular highlights, shadows, blur,
  and refraction belong to the system.
- **At most four layer groups.**
- Appearances are authored as `default`, `dark`, and `mono`; the system derives
  clear light, clear dark, tinted light, and tinted dark.

## Composition

Three upright glass panes standing in a row, overlapping, narrowing from left to
right, all centred on one horizontal beam that crosses them and stops short of
the canvas edges.

The panes overlap so that they read as glass rather than as buttons: glass only
reads as glass when something is visible through it, and with nothing behind
them the separated panes read as opaque plates. Overlap plus a distinct hue per
pane produces mixed colours where they cross, and that mixing is the evidence.

Every variation runs along the light path and only along it — the panes get
narrower and brighter as the beam advances, and the beam narrows once per pane.

### Geometry

Canvas 1024 × 1024. Panes are rounded rectangles, corner radius 56, overlapping
by 60pt at each junction, all centred on y = 512.

| Pane | x | y | Size |
| --- | --- | --- | --- |
| 1 | 152 | 172 | 340 × 680 |
| 2 | 432 | 222 | 280 × 580 |
| 3 | 652 | 272 | 220 × 480 |

The beam is a tapered polygon centred on y = 512, running x = 96 to x = 928 with
both ends inside the canvas. Half-width starts at 62 and loses 14 in each pane's
**exclusive** span — 152–432, 492–652, 712–872 — leaving at 20.

Taking the steps from each pane's exclusive span rather than its full span is
load-bearing. The full spans overlap, and knots derived from them are not
monotonic in x, which produces a self-intersecting path that happens to render
acceptably. Assert monotonicity where the path is generated.

## Layers

Four groups, declared **front to back**. Declaration order is front-to-back: the
first entry is painted on top, and a full-bleed background listed first hides
everything above it, silently and with no diagnostic.

| # | Group | Contents | Material |
| --- | --- | --- | --- |
| 1 | `pane 3` | rightmost, smallest, brightest | glass, translucency 0.95 |
| 2 | `pane 2` | middle | glass, translucency 0.80 |
| 3 | `pane 1` | leftmost, largest, darkest | glass, translucency 0.70 |
| 4 | `beam` + `ground` | beam in front of ground | no material |

Glass groups set `specular: true` and `shadow: {kind: neutral, opacity: 0.5}`.
The fourth group sets `specular: false`, translucency disabled, shadow opacity 0.

`specular` is authored in its **boolean** form. The Icon Composer 2 enum form
(`"automatic"`, `"inside"`, `"outside"`) crashes the `actool` shipped with
Xcode 26.4 with an uncaught exception reported only as "the data couldn't be
read", with no indication of the offending key.

Three consequences of this split are worth keeping:

- **The beam sits behind the glass**, so it is full brightness in free air and
  covered where the panes cross it. That covering is the transmission. Splitting
  the beam into in-glass and in-air spans is equivalent in principle and worse in
  practice: cutting a stroked path forces each span to terminate, and round caps
  at those terminations pile into bright dots along the beam.
- **The beam carries no material at all.** With the system material, a bright bar
  with specular highlights reads as a glass rod lying across the composition.
- **That is also what makes the layout fit.** Per-pane roughness needs per-pane
  groups, and three panes plus a beam plus a ground is five. Once the beam has no
  material its settings are identical to the ground's, so they share a group.

## Appearances

`default` and `dark` are both authored, as two artworks per group swapped by
`opacity-specializations` on `appearance: "dark"`. `mono` is left to system
derivation as a verified default rather than an omission: the derived tinted and
clear renditions meet the gate below on this artwork.

Dark is designed, not derived. The ground goes near-black and the glass recedes
further while the beam holds its colour, so the dark appearance is more subdued
without being less legible — it measures the highest beam contrast of any
rendition.

Without an explicit dark artwork the two appearances are the same picture: the
system has nothing to derive a subdued variant from when the artwork is already
dark, and separation measures 0.2%.

**This is a behaviour change against the shipped icon**, whose Default is a
light-ground appearance. The concept does not survive a light ground: a beam
bright enough to read inside the glass is invisible against a pale ground, and
one saturated enough to read against the ground loses its contrast inside the
glass. A dark ground is the only one where a single beam does both.

## Palette

Colours are hardcoded in the layer SVGs. There is no separate palette: the
`--product-mark-*` block in `src/styles.css` is deleted, along with the regular
expression in `scripts/generate-app-icon.ts` that parsed it.

| Element | Default | Dark |
| --- | --- | --- |
| Ground | `#0A1622` | `#04090F` |
| Pane 1 | `#2A3F78` | `#1D2C57` |
| Pane 2 | `#17758C` | `#0F5364` |
| Pane 3 | `#2A9880` | `#1F7A66` |
| Beam | `#7CE8FF` | `#7CE8FF` |

Three hues, ascending in luminance from left to right, so the progression
survives mono. Saturating the beam costs contrast and the material pays it: the
glass ladder sits where it does because `#7CE8FF` has to clear it.

## Source and build

- `src-tauri/AppIcon.icon/` — `icon.json` plus `Assets/*.svg` — is **tracked
  source**, edited directly or through Icon Composer, which opens the format.
  Nothing generates it.
- `src-tauri/icons/` stays **entirely ignored**. No un-ignored subpath: the
  directory keeps the property that nothing in it is source.
- `bun run icon` compiles only — run `actool` against the tracked document, copy
  `Assets.car` and `AppIcon.icns` into `src-tauri/icons/`.
- `tauri icon` is dropped. It emits a Windows Store tile set, an Android mipmap
  tree, and iOS assets for a product that ships a macOS `.app`. `bundle.icon`
  narrows to the `.icns` alone.
- `src-tauri/Info.plist` is tracked and referenced explicitly through
  `bundle.macOS.infoPlist` rather than resting on the filename convention.
- `--minimum-deployment-target` takes a deliberate value. The current `14.0`
  predates the adaptive document.

`actool` matches the document by filename: compiling a document not named
`AppIcon.icon` while passing `--app-icon AppIcon` exits 0 and emits only the
partial `Info.plist`, with no `Assets.car` and no error.

Back-compatibility below the current design generation is **declined**. Apple's
route is that Xcode generates those images at build time; this repository has no
Xcode target. `AppIcon.icns` is what a system without adaptive icon support
falls back to, and the product targets macOS 26 and later.

Two things to settle while implementing: whether `build.rs` still needs its
1 × 1 fallback PNG once `bundle.icon` lists only the `.icns`, and what remains of
`scripts/generate-app-icon.ts` at roughly twenty lines.

## Acceptance

`ictool` exports every rendition offline, so structural failure is caught by
machine and taste stays with the user. Every threshold below is calibrated
against a design that was built and rejected, so each one is known to fail
something.

1. **Artefacts exist.** `Assets.car` and `AppIcon.icns` are present and
   non-empty. Never trust `actool`'s exit code.
2. **Beam versus glass** ≥ 0.20 Weber, per pane per rendition, sampled in each
   pane's **exclusive** span. In the overlap bands the glass doubles up and local
   contrast falls to nearly zero although the beam reads fine, so an assertion
   sweeping the whole beam fails a correct icon. Tightest cell: ClearDark,
   pane 3, 0.23 — structural, since pane 3 is the most transmissive glass.
3. **Beam versus ground** ≥ +0.5 Weber, per rendition, sampled where the beam
   crosses bare ground. Signed: light must be brighter than what it crosses.
   Rejected light-ground variants measured 0.048 and −0.231; this design runs
   2.66 to 9.86.
4. **Default versus Dark** mean-luminance separation ≥ 3%. This design measures
   6.2%. It replaces "the six renditions are mutually distinct", which an icon
   with no dark specialization passes at 0.2% separation.
5. **32pt legibility** ≥ 0.25 Weber between the beam's row band and the bands
   immediately above and below, per rendition. This design measures 0.37 to 0.99;
   the rejected light-ground variant measures 0.01.

Where a threshold here and the test disagree, **the test is authoritative** —
it is the executable copy.

This gate is not composition-agnostic, and should not be. It knows the beam is a
horizontal band across the vertical centre and that the panes occupy three known
spans. A generic assertion could only check that renditions differ, which is
exactly the check that let the shipped icon collapse in tinted and clear without
anyone noticing.

## Deliberately not

- **A perspective stack.** Panes offset along a shared diagonal read as depth,
  but as a perspective effect rather than a direct statement.
- **Overlap as a depth device.** Overlap expresses depth only when shapes are
  offset along a viewing axis. Side by side it expresses transparency, which is
  what this composition wants from it.
- **Luminance as the diminishing axis.** On a dark ground the end of a darkening
  progression is the background colour. A variant that darkened the panes along
  the light path lost its third pane entirely at 32pt. Diminish by size.
- **A split beam**, for the round-cap artefact described above.
- **A light ground**, for the two-sided contrast reason described above.
- **Thin converging rays.** The most light-like beam form built, and the only one
  that breaks Apple's guidance on thin line weights: at 32pt they smear into a
  band less legible than a plain bar.
- **`refraction` and `blur`.** Both are inert before macOS 27 — verified
  byte-identical on this toolchain across three spellings. Writing settings the
  current toolchain cannot verify leaves a trap for whoever moves to Xcode 27.
- **Per-pane dispersion as an optical effect.** The three hues return as the
  panes' own fills, which is buildable under flat opaque artwork and survives
  mono. Dispersion produced by refraction does neither.

## Where the reasoning lives

| Ticket | Owns |
| --- | --- |
| [#97](https://github.com/prisena/prisena/issues/97) | Shape language and geometry, with two superseding amendments |
| [#98](https://github.com/prisena/prisena/issues/98) | Layer split and appearance contract, amended by #115 |
| [#115](https://github.com/prisena/prisena/issues/115) | The beam as light rather than glass, and per-pane roughness |
| [#99](https://github.com/prisena/prisena/issues/99) | Palette |
| [#100](https://github.com/prisena/prisena/issues/100) | Source and output contract |
| [#101](https://github.com/prisena/prisena/issues/101) | Acceptance gate |
| [#96](https://github.com/prisena/prisena/issues/96) | What macOS 27 changes, and what the local toolchain can verify |
