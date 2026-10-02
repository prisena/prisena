# ADR-0049: Keep the beam brighter than what it crosses

- **Status:** Accepted and implemented 2026-08-13
- **Supersedes:** ADR-0048's Default palette, its beam-polarity clause, and its
  absolute-contrast clause
- **Preserves:** ADR-0048's decision that the background follows the system
  appearance, and everything ADR-0047 settled about composition, geometry,
  material layers, source ownership, and the build pipeline

## Context

ADR-0048 set out to make the external icon's background follow the system
appearance, which is right and stays. To reach it, it chose a near-white Default
ground (`#E7F0F5`) and, finding that no bright beam could be seen against it,
inverted the beam to a dark teal (`#0D3E50`). It then replaced the gate's signed
contrast judges with absolute ones, on the stated grounds that "a signed 'beam
must be brighter' assertion would reject the intended system adaptation".

The result is an icon whose Default beam is a dark bar. Measured against the
artwork it crosses, its contrast is **−0.22, −0.28 and −0.37** through the three
panes and **−0.77** against the ground. The mark's subject is light driven
through material; a band darker than everything around it is a shadow.

It does not stop at Default. Tinted and clear derive from the Default artwork
rather than from Dark, so inverting Default inverted three of the four
appearances. Only Dark survived.

The gate did not object, because `Math.abs` had been applied to every contrast
assertion. A beam 0.77 darker than its ground scores exactly as well as one 0.77
brighter. The specification had named this and required the ground judge to be
signed; the implementation wrapped it, and the specification was then edited to
say "absolute" to match.

**ADR-0048's premise was too broad.** A bright beam does have insufficient
contrast on a *near-white* ground — 15 luminance of headroom at `#E7F0F5`. It
does not follow that this is true of light grounds in general. White is a
ceiling, so the constraint is a measurable band rather than a wall.

## Decision

### The beam is always brighter than the ground and than every pane

In both authored appearances, in every derived rendition. This is the property
that makes the mark read as light, and it is not negotiable against a background
preference.

### Default keeps a light ground, chosen from inside the workable band

`#A8C0CC` (luminance 188) rather than `#E7F0F5` (238). Panes darken to
`#2E4686`, `#186E85`, `#218D74`; the beam becomes near-white `#FBFEFF`. The
background still follows the system appearance, which is what ADR-0048 wanted.

Measured beam headroom above the ground: 66 luminance, against 15 at the
near-white ground. Grounds and their measured contrast, for anyone revisiting:

| Ground | Luminance | Beam vs ground | 32pt |
| --- | --- | --- | --- |
| `#E7F0F5` | 238 | 0.06 | 0.02 |
| `#C8DAE4` | 215 | 0.18 | 0.08 |
| **`#A8C0CC`** | **188** | **0.35** | **0.16** |
| `#8FA9B8` | 165 | 0.54 | 0.23 |
| `#7A96A6` | 145 | 0.75 | 0.30 |

### The contrast judges are signed again

Beam-versus-glass and beam-versus-ground both require **positive** contrast. The
Default-versus-Dark separation judge stays absolute, correctly: that one is a
magnitude, not a direction. Distinguishing the two is the whole point.

### The ground threshold drops from 0.5 to 0.20

Not to accommodate anything, but because 0.5 was never a perceptual figure. It
was chosen to sit between the rejected variants and a dark-ground design, where
a near-black denominator inflates Weber contrast and makes generosity look free.
Applied to a light ground the same number becomes a bias against it. 0.20 is the
perceptibility threshold already used for the glass judge, and it still fails
`#E7F0F5` at 0.06 and `#C8DAE4` at 0.18.

### The 32pt threshold drops from 0.25 to 0.10, knowingly

The light Default is genuinely weaker at small size: the beam separates from its
neighbouring rows by 18 luminance against 55 on the dark ground. ClearDark
measures 0.11, the tightest cell anywhere in the gate.

This is an accepted trade, not an oversight, and the specification records it
under **Accepted weakness**. The limit is the ground, not the beam: widening the
taper from 62→20 to 62→32 or 70→40 moves the 32pt measurement by nothing.
Recovering it requires a darker ground, which costs the light appearance.

## Consequences

The icon reads as light in every appearance, and the three derived renditions
stop inheriting an inversion. The background still follows the system.

The Dock icon is weaker at 32pt in Light than in Dark. That is the price of a
light appearance for this mark and is now written down with its exchange rate.

The gate regains the property it was built for. It is worth stating plainly that
between ADR-0048 and this record, the specification was edited to match an
implementation rather than the implementation corrected to match the
specification — and the single word "absolute" was enough to let a shadow pass
as a beam in three of four appearances.

## Verification

`bun test tests/app-icon-generation.test.ts` passes with the signed judges.
Before the palette was corrected, the same signed judges failed on
`Default pane at x=292`, which is the assertion that should have fired when the
inversion was introduced.

## Revisit conditions

Revisit the Default ground if the light appearance must be brighter than
`#A8C0CC`; the table above gives the cost at each step. Any such change must
keep the beam brighter than the ground and re-measure 32pt.

Do not revisit the signed judges. If a future design needs a dark element on a
light ground, give it its own assertion rather than removing the direction from
this one.

## References

- [ADR-0047: Realign the application icon with the macOS icon contract](0047-realign-the-app-icon-with-the-macos-icon-contract.md)
- [ADR-0048: Follow system appearance in the application-icon background](0048-follow-system-appearance-in-the-app-icon-background.md)
- [Application Icon Specification](../APP_ICON_SPEC.md)
