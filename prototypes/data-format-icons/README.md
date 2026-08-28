# Structure Role system — throwaway prototype

> **PROTOTYPE / STATIC FIXTURE / THROWAWAY.** This route calls no Tauri
> command, Adapter, filesystem source, remote source, persistence, or mutation
> API. It contains no copied project logo and makes no new support claim.

Question tested for [Prototype the cross-format Structure Role
system](https://github.com/prisena/prisena/issues/209): which cross-format
roles, exact Native Kind mappings, local silhouettes, and same-role colors make
the five current formats scannable without turning tree depth, Target identity,
Evidence, or Status into Structure semantics?

The recommended candidate model is deliberately two-layered:

- **Structure Role** owns one Light/Dark categorical color across formats.
- **Native Kind** owns the distinct glyph silhouette and exact visible term.

The prototype contains eleven admitted candidate roles:

`schema-contract`, `revision`, `metadata-inventory`, `data-artifact`,
`layout-coordinate`, `physical-group`, `field-segment`, `encoded-unit`,
`pruning-structure`, `deletion-vector`, and `stored-payload`.

`structure.role.other` is a neutral total-registry fallback reserved for a
genuinely retained unknown Native Kind. No current fixture uses it. A value
rejected before Session publication does not become an `other` node.

Important distinctions exercised by the fixtures:

- Parquet Row Group, ORC Stripe, and Avro Data Block share
  `physical-group` color but keep three silhouettes and names.
- Parquet Column Chunk and ORC Column share `field-segment`; they are not
  renamed as one object.
- Parquet Page and data-bearing ORC Stream share `encoded-unit`, while Index
  Page, ORC index/Bloom Streams, and Paimon Index Entry use
  `pruning-structure` and retain their different scopes. Presence and coverage
  never claim that a query actually used the structure or produced pruning.
- All thirteen pinned ORC `Stream.Kind` values are represented, including the
  four values the current production badge does not name explicitly.
- Avro Header is metadata inventory, not Writer Schema.
- Paimon Manifest Occurrence, shared Manifest Artifact, and Manifest Entry
  Occurrence have separate glyphs even though they share one role color.
- A nested Paimon Parquet, ORC, or Avro data file reuses the child format's
  mapping; Paimon ancestry never changes its role ID or role color.
- Deletion Vector uses a neutral categorical role color, never danger red.
- Stored payload is a typed Live Detail route child that re-presents retained
  bytes; it is not an Open-time Structure Node or a Data File.

Presentation-only headings and projections—Overview, collection routes,
Manifest List headings, Current Revision/View gateways, CSV overview readings,
Preview, Physical entries, and Run results—are explicitly shown as outside the
formal Native Kind mapping. The nine Future identities remain Target-only
context; their illustrative anatomy does not enter this vocabulary.

## Variants

Three structurally different review surfaces share one route and the floating
development switcher:

- `A — Workbench Tree`: populated Explorer/Editor/Outline/inspector density,
  with role/native/evidence fields visible together.
- `B — Role Atlas`: role-first cross-format matrix with every current fixture,
  semantic ID, Native Kind, glyph asset ID, placement, empty cell, fallback,
  and presentation-only boundary.
- `C — Stress Lab`: all 43 current specimens are covered exactly once; labels
  are hidden by default and Light/Dark surfaces compare idle, hover, focus,
  selected, partial-evidence, diagnostic monochrome, and 12 px states. A small
  cross-role adjacency strip exposes the closest candidate role colors without
  preempting the later complete color-topology decision.

All three switch Light/Dark, and the page shell switches with them, so a light
specimen is never reviewed as a bright island inside a permanently dark
surround.

Run from the repository root:

```bash
bun run prototype:data-format-icons
```

Open:

```text
http://127.0.0.1:1422/data-format-icons-prototype.html?variant=A
http://127.0.0.1:1422/data-format-icons-prototype.html?variant=B
http://127.0.0.1:1422/data-format-icons-prototype.html?variant=C
```

Use the corner switcher or the `Alt+←` / `Alt+→` chord. All state is
in memory and resets on reload. The route is excluded from the normal product
entry, and the switcher is additionally guarded by `import.meta.env.DEV`.

## Decision to capture after review

The proposed winner is the shared contract behind all three views: Role owns
color; Native Kind owns silhouette and text; Evidence/Status compose without
recoloring; indentation is presentation only. The selected mapping must be
recorded before canonical SVG masters and registry entries are assembled.

After acceptance, capture this full prototype on a throwaway branch. Rebuild
the accepted mapping properly under `design/icon-system/`; do not promote this
fixture code directly into production.
