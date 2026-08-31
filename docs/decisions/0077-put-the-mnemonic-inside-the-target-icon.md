# ADR-0077: Put the mnemonic inside the Target Icon

- **Status:** Accepted 2026-08-28
- **Decision owners:** Repository owner
- **Amends:** [ADR-0076](0076-give-identity-weight-and-keep-structure-quiet.md), which
  decided that a Target Icon is a filled block with its class silhouette knocked
  out. The two-tier principle it set — identity carries weight, structure stays
  quiet — is unchanged. What is knocked out of the block changes, and the block
  itself is now profile-dependent.
- **Depends on:** [ADR-0075](0075-own-semantic-marks-through-a-compiled-source-graph.md),
  whose per-Render-Profile rendition requirement this relies on rather than
  works around.

## Context

ADR-0076 chose the Weighted scheme after a comparison that stripped labels and
colour, on the grounds that the file-versus-structure distinction has no textual
fallback while format identity always has one in the file extension. That
reasoning held, but it left a consequence unaddressed: with hue removed, the
fourteen Target Icons collapse into identical solid blocks. The class silhouette
inside them distinguishes a file from a table format, not Parquet from ORC, so
on monochrome, forced-colors and colour-vision-deficient surfaces the mark stops
carrying identity at all.

The target-identity research had already listed two-letter mnemonics — `PQ`,
`OR`, `AV`, `CS`, `PM` and nine more — as candidate compact forms, so the
vocabulary existed. Where the letters sit turned out to be a measurement rather
than a preference. Two letters knocked out of a filled 16px block get a 5.29px
cap height, and 3.92px at 12px, against a working floor near 7px for UI
lettering. The obvious reading of "Weighted plus a mnemonic" therefore fails at
both compact profiles: the container consumes the room the letters need.

Separately, the seed colours do not survive contact with the real surfaces.
Measured against `--surface-sidebar`, seven of the fourteen fail a 3:1 non-text
floor somewhere — and the worse surface is light, not dark. Dark loses only Avro
at 1.18:1 and Hudi at 1.47:1; light loses RocksDB at 1.60, ORC at 1.87, Iceberg
at 1.94, Parquet at 2.37 and Delta Lake at 2.54.

## Decision

**The mnemonic replaces the class silhouette.** A Target Icon is a filled block
with its two-letter mnemonic knocked out in the surface colour. Identity now
rides a channel that monochrome, forced-colors and colour-vision deficiency all
leave intact, which a hue alone does not. The class the target belongs to —
file, table format, engine, key-value store — is no longer drawn inside the
mark; it remains registry metadata and stays available to text.

**The block is dropped at the compact-12 profile.** At 12px the mark is the bare
mnemonic in the identity colour, set in the monospace face, with no container.
The measurements leave no third option at that size: bare monospace letters
reach a 7.97px cap height where letters inside a block reach 3.92px, and a
single letter would merge Parquet with Paimon, LanceDB with LevelDB, and Vortex
with Velox. This is ADR-0075's per-profile rendition requirement working as
intended rather than an exception to it — the container appears only where it is
affordable, and no profile is a scaled copy of another.

**A rendered value is derived from its seed, per tone.** The seed remains the
recorded ancestry and is never painted directly. The rendered value is the
nearest lightness to the seed's own, moved in OKLab so hue and chroma direction
survive, that clears 3:1 against the surface it will sit on. A seed already
clearing the floor is left untouched.

## Considered options

- **Keep the class silhouette and accept that hue carries format identity.**
  Rejected: it is the failure ADR-0076's own comparison exposed, and it fails
  hardest on the surfaces that have no other channel.
- **A single letter inside the block.** Legible at every profile — 8.16px cap at
  12px — but three pairs share a first letter, so it makes Parquet/Paimon,
  LanceDB/LevelDB and Vortex/Velox the same mark.
- **Letters without a container at every size.** Legible and simple, but it
  discards the weight ADR-0076 chose the Weighted scheme for, and the two-tier
  hierarchy against neutral structure glyphs is the thing that survived the
  colour-stripped comparison.
- **One rendered colour for both surfaces.** Reaches 3:1 everywhere, and was
  rejected on a second measurement: it collapses the closest pair across the
  fourteen from dE 5.6 to **1.0**, because clearing both a near-black and a
  near-white surface confines every hue to one narrow lightness band. It buys
  contrast by destroying the separation the palette exists to provide.
- **A tinted fill with solid letters.** Same defect, less severely — closest pair
  dE 1.8 — and it also gives up the mark's weight.

Per-tone lightness keeps the closest pair at dE 5.5 against the seeds' own 5.6,
so it is the only candidate that fixes contrast without spending separation.

## Consequences

Every Target Icon needs two rendered values rather than one, and ADR-0075's
compiler is the right place to derive them: the registry stores the seed and the
floor, and the compiler emits the per-tone pair, so the values cannot drift from
the rule that produced them.

Two Render Profiles now differ in construction rather than size, which the
compiler must treat as two authored renditions. `compact-12` has no container;
`compact-16` and above do.

The mnemonics move from candidate to accepted for the five current targets. They
stay candidates for the nine roster targets, which have no supported route yet.
The trademark position is unchanged and is the reason this is safe: a
Prisena-authored two-letter form is not an upstream logo, and the canonical
project name remains mandatory wherever text identifies the target.

The seeds themselves are still not decided. This settles how a rendered value is
obtained from a seed, not which seeds to use, and the colour topology work still
owns cross-namespace collision and the final values.

The class silhouettes drawn in `prototypes/product-document-icons` are no longer
part of the Target Icon and become evidence for the comparison that rejected
them. `mnemonic-chooser-prototype.html` and
`target-colour-derivation-prototype.html` are the disposable evidence for this
decision under `docs/PROTOTYPE_GOVERNANCE.md` and stop evolving.
