# ADR-0047: Realign the application icon with the macOS icon contract

- **Status:** Accepted 2026-08-13. **Specification only; not implemented.** The
  shipped icon is still generated from `PrisenaMark` and does not satisfy this
  decision. The buildable specification is
  [Application Icon Specification](../APP_ICON_SPEC.md)
- **Date:** 2026-08-13
- **Decision owners:** Repository owner and prototype maintainers
- **Follows:** ADR-0004 and ADR-0005 for product identity
- **Preserves:** The Prism Stack concept selected in GitHub issue #4 — light
  driven through successive inspection layers

## Context

The bundled icon was drawn as a single inline SVG and compiled into an Icon
Composer document by `scripts/generate-app-icon.ts`. Rendered through `ictool`
across every appearance, it fails Apple's app-icon contract in four independent
ways.

It draws its own enclosure inside an 824pt inset, so the system enclosure wraps
around a second rounded square. It bakes drop shadows, bloom, specular
highlights, and a three-quarter perspective projection into the artwork, and its
document sets `specular: false` with translucency disabled — declining the
system material and hand-painting a static substitute for it. It ships two
mutually exclusive full-artwork layers switched by opacity rather than a layer
stack the system can render per layer. And its beam — the whole meaning of the
mark — disappears in the mono-derived tinted and clear renditions, which nothing
in the repository looked at or asserted.

None of this is a matter of taste. Each item contradicts published guidance, and
the tinted and clear failures were invisible because the only assertion in place
was that the Default rendition differed from Dark.

Separately, no accepted decision had ever fixed the brand palette. ADR-0005
covers naming and identifiers only. The shipped hues lived in `src/styles.css`
because that is what the first mark happened to use.

## Decision

Adopt the specification in [`docs/APP_ICON_SPEC.md`](../APP_ICON_SPEC.md).

Four commitments carry beyond the artwork itself and belong in the decision
record rather than only in the specification.

### The system owns the material

Artwork layers stay flat, opaque, and full-bleed. Specular highlights, shadow,
blur, refraction, and the enclosure are the system's. This reverses the previous
approach, in which the artwork hand-painted every one of them and switched the
system's off.

### The Icon Composer document is tracked design source

`src-tauri/AppIcon.icon/` is committed and edited directly or through Icon
Composer, which opens the format. Nothing generates it. Generating `icon.json`
would put group material settings inside TypeScript, where the design tool can
read them once and never write them back — the same coupling this decision
removes from the artwork.

`src-tauri/icons/` remains entirely ignored build output, with no un-ignored
subpath, so the directory keeps the property that nothing in it is source.

### Default becomes a dark-ground appearance

This is a **visible behaviour change**: the shipped Default is light-ground.
The concept does not survive a light ground, and the reason is structural rather
than aesthetic. A beam bright enough to read inside the glass is invisible
against a pale ground; one saturated enough to read against the ground loses its
contrast inside the glass. A dark ground is the only one where a single beam
does both. Default and Dark are then separately designed, not one derived from
the other.

### Structural failure is asserted, taste is not

`ictool` exports every rendition offline, so an appearance collapsing is a test
gap rather than a judgement call. The gate carries five assertions, each
calibrated against a design that was built and rejected during this work, and it
knows this composition deliberately. A composition-agnostic assertion could only
check that renditions differ, which is the check that let the current failure
ship.

## Consequences

The icon gains the system material it was reimplementing by hand, and every
appearance variant stands on its own rather than three of six degrading
unwatched. The artwork becomes editable in the tool built for it.

The build narrows. `tauri icon` is dropped, along with the Windows Store tile
set, Android mipmap tree, and iOS assets it produced for a product that ships a
macOS `.app`. `scripts/generate-app-icon.ts` loses its React render, its
stylesheet palette regex, its SVG assembly, and its document construction,
retaining an `actool` invocation and two file copies.

`PrisenaMark` and the `--product-mark-*` block in `src/styles.css` are removed.
The component already has no interface consumer; the variables are read only by
the build script's regular expression.

Back-compatibility below the current design generation is declined. Apple's route
is that Xcode generates those images at build time, and this repository has no
Xcode target; `AppIcon.icns` covers systems without adaptive icon support.

The acceptance gate is coupled to the composition. Changing the composition
changes the gate, which is the cost of an assertion strong enough to be worth
running.

## Verification

Every threshold in the specification was measured on documents compiled with
`actool` from Xcode 26.4 and exported with `ictool`, on macOS 26.5.2. Each was
calibrated against a rejected design so that it fails something rather than
merely passing the chosen one.

The specification itself is **not yet implemented and therefore not verified as
a whole**. Implementation must satisfy the five assertions before this record
moves to implemented.

## Revisit conditions

Revisit the material clauses when the toolchain moves to Xcode 27: `refraction`
and the four-way `specular` alignment are inert before macOS 27, and the enum
form of `specular` crashes the current `actool`.

Revisit the declined back-compatibility if the product ships below macOS 26.

Revisit the palette if the product acquires a wordmark or a wider visual system;
this decision fixes colour for the icon only.

## Rejected alternatives

- **Fix the pipeline and keep the composition.** Rejected because three
  perspective panes with bores are unreadable at 32pt whatever the pipeline
  does.
- **Redraw the concept from scratch.** Rejected because it discards the Prism
  Stack semantics already settled in GitHub issues #4 and #10.
- **A perspective stack, flattened.** Rejected because offsetting identical
  panes along a shared diagonal reads as a perspective effect rather than a
  direct statement.
- **A light-ground Default.** Rejected for the two-sided contrast reason above,
  after building it: it scored the best in-glass contrast of anything tested and
  produced the worst icon.
- **Solar Through Ice as a material reference.** Withdrawn in GitHub issue #8.
  It is an AI render that bakes reflections, bloom, and volumetric glow into the
  artwork, which is precisely what the platform supplies.
- **Asserting only that the six renditions differ.** Rejected because an icon
  with no dark specialization passes it at 0.2% separation.

## References

- [Application Icon Specification](../APP_ICON_SPEC.md)
- [The macOS 27 App-Icon Contract](../research/macos-27-icon-contract.md)
- [ADR-0004: Prisena product name](0004-prisena-product-name.md)
- [ADR-0005: Prisena technical identity](0005-prisena-technical-identity.md)
- [ADR-0006: Keep brand exploration in GitHub Issues](0006-brand-exploration-in-github-issues.md)
- [Brand foundation map](https://github.com/prisena/prisena/issues/1)
