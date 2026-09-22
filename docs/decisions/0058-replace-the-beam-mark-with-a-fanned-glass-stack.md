# ADR-0058: Replace the beam mark with a fanned glass stack

> **Source-location maintenance, 2026-09-22:** The independent glass renderer
> was retired from the working tree. Its [design record](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/icon-glass/README.md)
> and [renderer source](https://github.com/prisena/prisena/blob/425e30f0dca6344d3f6343908303d7a970ba6f9a/prototypes/icon-glass/GlassAppIcon.tsx)
> replace the historical source location below. The original decision body and
> the production App Icon source/build contract remain unchanged.

- **Status:** Accepted 2026-08-21
- **Supersedes:** ADR-0047's composition, geometry, palette, and acceptance-gate
  clauses, and ADR-0049 entirely — it exists to keep the beam brighter than what
  it crosses, and there is no beam. The buildable specification is
  [Application Icon Specification](../APP_ICON_SPEC.md)
- **Preserves:** ADR-0047's platform contract in full — flat opaque full-bleed
  artwork, at most four groups, the system owning the material, the Icon Composer
  document as tracked hand-authored source, and `src-tauri/icons/` staying
  entirely ignored build output. ADR-0048's decision that the background follows
  the system appearance also stands
- **Decision owners:** Repository owner

## Context

The mark ADR-0047 accepted is three upright panes in a row crossed by one
horizontal beam. It was built to a careful specification and it passes its gate.
This decision replaces it for design reasons rather than technical ones: a new
concept was drawn, reviewed, and preferred.

The replacement is three overlapping glass plates, tilted by different amounts so
they read as a fanned stack.

ADR-0047 named two things it deliberately declined that this composition does:

- **A perspective stack.** "Panes offset along a shared diagonal read as depth,
  but as a perspective effect rather than a direct statement."
- **Overlap as a depth device.** "Overlap expresses depth only when shapes are
  offset along a viewing axis. Side by side it expresses transparency."

Both objections were correct about what those devices do. The judgement that they
are the wrong things to do is the part being reversed, and it is a taste call
that the repository owner has made. Recording it that plainly matters more than
constructing a technical justification after the fact.

## Decision

Adopt the composition, geometry, palette, and acceptance gate in
[`docs/APP_ICON_SPEC.md`](../APP_ICON_SPEC.md).

Four points carry beyond the artwork.

### The beam is gone, and its constraints go with it

The beam was the mark's meaning under ADR-0047, and the gate was built around it:
three of five assertions measured beam contrast. Removing it removes all of them,
and the gate is rewritten rather than adapted.

It also frees the Default ground. ADR-0047's ground was pinned near `#A8C0CC`
because a near-white ground left a near-white beam no headroom, and that produced
its documented accepted weakness — a light appearance measurably weak at 32pt.
With nothing that has to out-shine the ground, the ground can be light. It is
`#DCE5EE`, and the light appearance is no longer the weak one.

### The glass stays the system's, again

This is not a reversal of ADR-0047 but the place it is easiest to reverse by
accident. The design was prototyped as a full glass renderer in SVG — refraction
through `feDisplacementMap`, a measured edge profile, frosting, scattering — and
none of that ships. Apple's guidance is explicit that specular highlights,
shadows, bevels, blur, and glow belong to the system and must not be baked into
artwork, and ADR-0047 exists because a previous icon baked them.

What crosses over from the prototype is geometry and palette only. The prototype
stays under `src/prototypes/icon-glass/` as the design record and as a way to
view the mark outside macOS; it is not on any production path.

### Legibility is carried by luminance, not hue

Tinted and clear renditions derive from luminance alone. The three plates
therefore form an explicit luminance ladder in both authored appearances, and the
gate asserts it on the source fills.

This is not theoretical. A palette that looked correct on screen had plates 2 and
3 within 0.006 relative luminance of each other in the dark appearance; the front
plate survived Default and Dark and disappeared in all four derived renditions.
The ladder assertion is the executable memory of that.

### The gate measures outlines, not regions

ADR-0047's gate sampled each pane's exclusive span. That worked because its panes
stood side by side with narrow overlaps. Here the front plate is mostly covered:
its exclusive area is a sliver 27px wide at its widest, so a region sample
measures something the eye barely sees.

The new gate instead measures the step across each plate's outline, comparing the
plate it crosses against the two of them together. That is where a stacked mark
is actually read, and it is the assertion that catches an over-transparent front
plate — which was a real failure during construction, measuring 0.06 where 0.10
is required.

## Consequences

- `src-tauri/AppIcon.icon/Assets/` replaces `pane-*` and `beam-ground-*` with
  `plate-*` and `ground-*`. Eight files, unchanged in count.
- `tests/app-icon-generation.test.ts` is rewritten. Six tests, 146 assertions.
  All three failure modes hit during construction were replayed against it and
  each is caught.
- ADR-0047's accepted weakness — the light appearance weak at 32pt — no longer
  applies. The tightest cell in the new gate is ClearLight's front-plate outline
  at 0.11 against a 0.10 threshold, and it is documented in the specification.
- Nothing in the build pipeline changes. `bun run icon` still compiles only, and
  `bundle.icon` still lists the `.icns` alone.
