# ADR-0110: Preview logical Paimon rows at table and layout scopes

- **Status:** Accepted for implementation following the owner's 2026-09-07 request
  for Preview at the current Paimon hierarchy, like Parquet
- **Extends:** ADR-0025's Physical File Rows boundary, ADR-0027's pinned table
  read semantics, and ADR-0040's File-Tab-owned Preview

Paimon previously offered Preview only inside an admitted data file. Table,
Snapshot, bound Schema, Current Revision, data membership, and the layout root
now preview the bound table's logical rows. A retained Partition or Bucket
Coordinate previews that exact population. Manifest, Changelog, Index and DV
metadata routes do not acquire a logical row population by implication.

The leaf resolves opaque layout references against the Session's retained
account and selects complete native scan splits by exact serialized partition
bytes and, for a Bucket Coordinate, bucket ID plus file-written total buckets.
Paimon's pinned reader owns merging, deletes, DV masking and schema mapping.
Individual Manifest occurrences or subsets of files inside a merge split must
never be substituted for that logical population. Data-file and nested format
Preview keep their existing physical semantics.

Core serializes this read with the process execution gate, validates the entire
provider-readable source inventory before and after it, and publishes no Run,
Plan, SQL draft or Latest Run change. The new local-only command is
`preview_paimon_rows(sessionId, scope, offset, limit)`. Remote tables retain
their existing Query and physical-file Preview paths; logical Preview reports
an explicit unsupported outcome there.

The request defaults to 50 rows, clamps to 100, accepts offsets through 10,000,
projects at most 64 top-level logical columns, truncates rendered cells at
4,096 characters, and rejects responses over 2 MiB. One extra row establishes
whether another window exists; until exhaustion, `totalIsExact: false` labels
`total` as a lower bound. A 30-second asynchronous timeout discards the read
result; it is not a claim of hard native decoder-memory or worker-drain bounds.
Each page rereads the same ordered pinned splits; no retained scan cursor,
saved result cache or source mutation is introduced.

Validation includes all ten demo tables against the production SQL seam,
partition/bucket population equivalence, paging, foreign references,
containment refusal, strict decoding and File-Tab ownership. Browser Mock is
presentation evidence only.

On 2026-09-07 the local debug application passed native picker → table Preview
(12 rows) → east partition Preview (6 rows) → bucket Preview (3 rows) against
`test-data/paimon-demo/partitioned_buckets`, retaining one File Tab and the exact
Snapshot-3 label. The Browser Mock passed table/partition/bucket interaction and
1440×920 / 1080×700 light/dark layout checks with no document overflow; the
final page reload had no new console errors. These checks do not close the
separate remote, distribution, complete presentation-matrix or native-diagnostic
release gates.
