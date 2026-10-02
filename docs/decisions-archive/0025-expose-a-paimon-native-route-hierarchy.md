# ADR-0025: Expose a Paimon-native route hierarchy in one Structure View

- **Status:** Accepted
- **Date:** 2026-08-07
- **Relates to:** ADR-0012 (adapter-defined Structure Views), ADR-0015 (Parquet
  page inspection and inline data preview), ADR-0021 (the table directory as one
  Inspection Target), ADR-0023 (open-time containment), ADR-0024 (structure
  evidence from the validated walk)
- **Supersedes:** nothing
- **Amended by:** ADR-0051's complete native retention and bounded Retained
  Value Reference projection for large `DataFileMeta` and root JSON values
- **Scope:** Which routes a Paimon File Tab exposes, what evidence each carries,
  and how inline preview is defined there. The contracts that carry this and the
  query semantics are decided separately.

## Context

A Paimon table's native structure is a chain: a snapshot names manifest lists,
which name manifests, which record entries about data, changelog, and index
files. Readers, by contrast, often think in partitions and buckets. ADR-0012
permits an adapter to define several Structure Views over the same nodes, so
both organisations are expressible.

The existing Parquet routes place an independently paged inline current-data
preview beneath every structure route. Carried into a Paimon table unchanged,
that preview would be actively misleading: a primary-key table's data file holds
one LSM run, so its stored rows carry `_KEY_*`, `_SEQUENCE_NUMBER`, and
`_VALUE_KIND`, are not deduplicated by key, have no delete markers or deletion
vectors applied, and follow the schema version they were written under. Those
rows are evidence about the file. They are not the table's rows.

Verification against real fixtures established what evidence is actually
reachable, and that `ManifestEntry::kind()` and `bucket()` are `pub(crate)` while
the type's own serde model exposes them.

## Decision

- **One Structure View for this slice, following Paimon's native chain.**
  Partition and bucket appear as attributes of a manifest entry rather than as
  route levels. A partition- and bucket-oriented view remains possible under
  ADR-0012 and is deferred; the manifest layer is itself the evidence this
  product exists to show, not an implementation detail to route around.
- **Routes and evidence:**

  | Root | Route | Question answered | Evidence |
  | --- | --- | --- | --- |
  | File | Overview | Which table was opened, bound to which snapshot? | Table directory path, Target Revision, commit kind, record counts, table options, containment status |
  | File | Snapshot | What does this snapshot declare? | Every snapshot field plus the snapshot file's own JSON text |
  | File | Schema | What shape does the current schema have? | Fields with field IDs, primary keys, partition keys, types |
  | File | Manifests | Which manifests constitute this snapshot? | Base, delta, and changelog manifest lists plus the index manifest; per manifest the size, added and deleted file counts, schema ID, partition statistics, and bucket and level ranges |
  | File | Manifests / Manifest | Which file changes does one manifest record? | Paged entries: ADD or DELETE kind, partition, bucket, level, row count, delete row count, sequence-number range, schema ID |
  | File | Manifest / Data file | What does one data file declare? | Every `DataFileMeta` field, including min and max key, key and value statistics, sequence range, level, creation time, delete row count, embedded index, and external path |
  | File | Data file / Parquet levels | How is this Parquet file organised physically? | The existing Row Groups, Column Chunk, and Page routes, unchanged |
  | Query | Query | What read-only SQL should run against this table? | Unchanged from the Parquet path |

- **Snapshot is its own route** because ADR-0024 makes the snapshot file's JSON
  text authoritative evidence. Overview is a derived summary; Snapshot is the
  original.
- **Inline preview at a data file shows Physical File Rows**, defined in
  `CONTEXT.md`: the rows as that file stores them, including system columns,
  before merge, delete-marker application, deletion-vector masking, or
  schema-evolution mapping. The preview carries an explicit, unavoidable label
  saying so and pointing at Query for the table's rows. System columns are shown
  as they are and labelled as Paimon system columns; hiding evidence would
  contradict the product's first principle.
- **ORC- and Avro-backed data files show their full `DataFileMeta`**, which comes
  from the manifest and is format-independent, while drill-in and preview report
  an explicit unavailable state. That state says the slice does not implement
  them. It must not say they are unsupported: reading ORC was verified to work,
  so this is a product cut, not a technical limit.
- **Opening a file as a standalone Parquet Target is offered only on
  Parquet data-file nodes.** Manifests are Avro and index files are a custom
  binary format, neither of which has a Target type to open. Per ADR-0021 the
  standalone Target and the file reached inside the table are distinct Targets
  with independent Sessions and no asserted relationship.
- **Query stays in the same File Tab** on the existing File-or-Query Route. This
  introduces no new Tab shape.

## Consequences

- The route tree is deeper than the Parquet one, and three of its levels are
  paged collections: manifests within a list, entries within a manifest, and the
  data files those entries name. Each needs the bounded-collection treatment the
  Parquet routes already have.
- The frontend route type can no longer be Parquet-shaped. Restructuring it, and
  deciding where the target-kind discriminator lives, is the seam decision.
- `CONTEXT.md` gains **Physical File Rows**, which gives specifications and UI
  copy one name for the distinction that would otherwise be re-explained, and
  mis-explained, in several places.
- Containment status becomes visible product evidence on Overview rather than an
  internal check, which is what makes ADR-0023's rejected-entry state meaningful
  to a reader.
- Entry kind and bucket must be read through the crate's serde model, since its
  accessors are `pub(crate)`. That is an implementation note for the seam, and a
  natural addition to the upstream report.
- `docs/PRODUCT_MAP.md` is not amended here, because none of this is implemented.
  The specification ticket carries the route table there when implementation
  lands.

## Alternatives considered

### Two Structure Views now, physical and logical

Rejected for this slice. ADR-0012 permits it, but building a second view before
the first exists doubles the Outline and Breadcrumb surface with no evidence yet
about which organisation readers actually reach for.

### Partition and bucket as route levels

Rejected. They are properties of an entry, and manifests already carry partition
statistics and bucket ranges, so promoting them to levels would impose a grouping
the snapshot does not itself express.

### No inline preview on data-file nodes

Rejected. Showing what a file physically holds is the tool's purpose, and a
primary-key table's system columns are among the most useful things it can show.
The risk is misreading, and the answer to misreading is an explicit label, not
withheld evidence.

### Route from the snapshot straight to data files

Rejected. It would read more smoothly and would discard the manifest layer, which
is where Paimon records what actually changed, with the statistics that explain
why a scan pruned what it pruned.
