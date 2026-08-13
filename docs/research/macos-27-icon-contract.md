# The macOS 27 App-Icon Contract

Status: research snapshot, 2026-08-13. Resolves
[GitHub issue #96](https://github.com/prisena/prisena/issues/96) on the brand
map. Findings marked **Observed** were produced on this machine
(macOS 26.5.2, Xcode 26.4, Icon Composer 1.4); everything else is Apple's
documentation as published on the research date.

## Question

Does macOS 27 change the app-icon contract relative to macOS 26 in any way that
binds Prisena's icon specification, and can that specification be written and
verified on a macOS 26 toolchain?

## Summary

**Nothing structural changed.** The canvas, the enclosure, the layer-group
ceiling, and the appearance annotations are the same in both releases. A `.icon`
document is not versioned against the OS; there is no 26-format and 27-format to
choose between.

**What changed is the rendering generation.** The same document is rendered with
a different material by macOS 27 than by macOS 26, and Icon Composer 2 exposes
new controls — refraction, and a specular alignment choice — that only take
effect on 27. Apple's own note is that on releases earlier than 27 the specular
alignment choices simply read as "on" and refraction has no visible effect.

**The design work is therefore not blocked by the toolchain, but one authoring
form is actively dangerous on it.** See the empirical section: writing the
Icon Composer 2 form of the `specular` setting crashes the `actool` shipped with
Xcode 26.4.

## What did not change

Taken from the [App icons HIG](https://developer.apple.com/design/human-interface-guidelines/app-icons),
whose change log shows its most recent revision on 2026-06-08 — i.e. this is the
guidance as refined for the 2026 release cycle, not carried over from 2025.

| Property | Value |
| --- | --- |
| Layout size, macOS | 1024 × 1024 px, square |
| Icon shape | Rounded rectangle, produced by **system masking** |
| Layer-group ceiling | 4 |
| Appearance annotations authored | `default`, `dark`, `mono` |
| Appearance renditions the system produces | default, dark, clear light, clear dark, tinted light, tinted dark |
| Colour spaces | sRGB, Gray Gamma 2.2, Display P3 |

The six renditions in that last row are exactly the six names `ictool` accepts:
`Default`, `Dark`, `ClearLight`, `ClearDark`, `TintedLight`, `TintedDark`. Clear
and tinted are derived from the mono annotation, which is why mono legibility
governs four of the six.

The guidance that constrains the artwork itself is likewise unchanged, and is
worth restating because the shipped icon contradicts all three:

- Layers are supplied **unmasked**. The system applies the enclosure shape.
  Pre-masked layers are called out as degrading specular highlights and making
  edges look jagged.
- The system supplies blurring, specular highlights, drop shadows between
  layers, beveled edges, and glows. Baking them into the artwork both
  duplicates and interferes with the dynamic versions.
- Foreground edges should be clearly defined; soft and feathered edges work
  against the system-drawn highlights.

One line of the design guidance bears directly on
[#97](https://github.com/prisena/prisena/issues/97): Apple recommends building
an icon around filled, overlapping shapes, and notes that overlap paired with
transparency and blurring is what produces depth. That is the sanctioned
substitute for the perspective stack.

## What did change

- **Rendering generation.** Icon Composer 2 can render the same document as
  macOS 26 or as macOS 27 for side-by-side comparison. Existing documents pick
  up the newer material automatically; no migration step is described.
- **Refraction**, a per-group control letting a layer pick up and transmit
  colour and shape from what is behind it, with adjustable strength.
- **Specular alignment.** Where the previous control was on or off, the new one
  chooses `Inside`, `Outside`, `Automatic`, or `Off`, and the light angle is now
  vertical to match the surrounding interface.
- **Icon Composer 2 itself** is a separate download requiring macOS 26.4 or
  later, so it runs on this machine even though Xcode here is 26.4.

Neither refraction nor the specular alignment choice has any effect on macOS 26.

## Targeting both releases

Apple's documented answer is that a single Icon Composer document serves both,
and that Xcode generates the images for older releases at build time from the
minimum-deployment setting on the target.

**That path does not apply to this repository.** Prisena has no Xcode target: it
is a Tauri application whose icon is compiled by invoking `actool` directly from
`scripts/generate-app-icon.ts`. Whatever back-compatibility Xcode would have
performed has to be either reproduced by that script or consciously declined.
This is a gap to settle in
[#100](https://github.com/prisena/prisena/issues/100), not a fact about the
platform.

## What the local toolchain can and cannot do

**Observed.** Method: take the shipped `src-tauri/icons/AppIcon.icon`, mutate a
single key of `icon.json`, then (a) compile with the same `actool` invocation the
build uses and (b) export the `Default` rendition at 512 px with `ictool`,
comparing the result byte-for-byte against the unmutated baseline.

| Mutation | `actool` (Xcode 26.4) | Effect on the rendered image |
| --- | --- | --- |
| none (baseline) | compiles | — |
| `"specular": true` | compiles | **changes the render** |
| `"specular": "automatic"` | **crashes** | not reached |
| `"translucency": {"enabled": true, …}` | compiles | **changes the render** |
| `"refraction": {"enabled": true, …}` | compiles | byte-identical: no effect |
| `"blur": 1.0` | compiles | byte-identical: no effect |

Three things follow.

1. **The Icon Composer 2 form of `specular` is not merely ignored on this
   toolchain — it takes `actool` down.** The failure is an uncaught exception
   inside `AssetCatalogFoundation` (`attempt to insert nil object`), surfaced as
   "the data couldn't be read", with no indication of which key was at fault. The
   Icon Composer 1.4 schema takes `specular` as a boolean; the four-way enum is a
   2-only form. Any spec written here must say which form is authored, because
   getting it wrong is a hard build failure rather than a degraded icon.
2. **Refraction is authorable but unverifiable here**, exactly as documented. It
   can be written into the document without breaking the 26 build, and it will
   do nothing until the icon is rendered by 27.
3. **The two settings the shipped document explicitly disables — `specular` and
   `translucency` — are precisely the two that do work on macOS 26.** The current
   `icon.json` sets `"specular": false` and `"translucency": {"enabled": false}`,
   so the icon forgoes the material it could already have had, on this release,
   with this toolchain.

One incidental finding, cheap to trip over: `actool` matches the document by
filename. Compiling a document named anything other than `AppIcon.icon` while
passing `--app-icon AppIcon` exits 0 and silently emits only the partial
`Info.plist` — no `Assets.car`, no error.

## Consequences for the specification

- **No version clause is needed for structure.** Canvas, enclosure, group
  ceiling, and annotations are common to both releases; the spec can state them
  once.
- **A version clause is needed for material.** The spec should say that
  `specular` is authored in its boolean form for as long as the build runs on
  Xcode 26, and that refraction is deferred rather than absent — it is a
  deliberate empty slot to be filled when the toolchain moves.
- **Nothing waits on Xcode 27.** Every constraint that shapes the artwork —
  full-bleed, unmasked, flat, opaque, at most four groups, legible at small
  sizes, mono-survivable — is identical across the two releases.
- **The back-compatibility question is ours, not Apple's**, because this
  repository drives `actool` without an Xcode target.

## Sources

- [Human Interface Guidelines: App icons](https://developer.apple.com/design/human-interface-guidelines/app-icons) — revised 2026-06-08.
- [Creating your app icon using Icon Composer](https://developer.apple.com/documentation/Xcode/creating-your-app-icon-using-icon-composer) — group ceiling, appearance annotations, specular and refraction controls, the 26-versus-27 comparison, and the pre-27 behaviour note.
- [Icon Composer](https://developer.apple.com/icon-composer/) — refraction and specular feature descriptions; the macOS 26.4 minimum.
- Local toolchain, for everything marked **Observed**: macOS 26.5.2 (25F84), Xcode 26.4 (17E192), Icon Composer 1.4 (build 97).
