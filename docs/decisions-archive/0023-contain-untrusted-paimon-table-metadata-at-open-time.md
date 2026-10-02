# ADR-0023: Contain untrusted Paimon table metadata at open time

- **Status:** Accepted
- **Date:** 2026-08-06
- **Relates to:** ADR-0021 (a chosen table directory authorizes reads confined to
  its own subtree), ADR-0022 (adoption of the Paimon crates is conditional on
  this gate)
- **Supersedes:** nothing
- **Amended by:** ADR-0050's staged capture, final Revision Witness validation,
  and atomic Session publication rules; ADR-0052's encoded, decoded, retained,
  source-read, high-water, and deadline admission budgets, which still do not
  claim to intercept the adopted decoder's hidden transient allocations;
  ADR-0054's capability-confined remote object closure
- **Scope:** Where containment runs, what it validates, what a violation does,
  and which residual risks are accepted. The route hierarchy, session lifecycle,
  and query registration consume this gate and are decided separately.

## Context

ADR-0021 records that a chosen table directory authorizes reads confined to its
own subtree, and ADR-0022 makes adoption of the Paimon crates conditional on a
containment gate, because at tag `v0.3.0` the crate follows manifest-supplied
paths without confinement on the ordinary local scan path:

- an absolute `_EXTERNAL_PATH` is returned verbatim by `data_file_path()`
  ignoring the bucket path (`spec/data_file.rs:406-410`) and opened directly
  (`table/data_file_reader.rs:327-331`);
- `join_path` is string concatenation and the deletion-vector path is formatted
  the same way, so parent segments are never rejected or normalized
  (`spec/data_file.rs:461-471`, `table/table_scan.rs:545`);
- the local operator is rooted at the filesystem root, not the table directory
  (`io/storage_fs.rs:24-28`), and read paths are never canonicalized;
- manifest Avro decoding is unbounded in both decompressed size
  (`spec/avro/ocf.rs:132-137`) and preallocated entry count
  (`spec/avro/mod.rs:116`).

Physical confinement is unavailable without changing the crate. `FileIO` is a
concrete struct, `Storage` is an enum fixed when the IO is built, the `io`
module's `FileRead` and `FileWrite` traits describe an already-opened file
rather than a substitutable IO layer, and `fs_config_build()` accepts no
arguments and hardcodes the root.

One structural property works in our favour. An Inspection Session binds one
committed snapshot, and a snapshot's manifest set is closed and enumerable, so
the complete set of paths that snapshot can cause the crate to open is knowable
before any scan begins.

## Decision

1. **Gate at open time over the pinned snapshot.** Before registering the table
   provider, Prisena walks snapshot to manifest list to manifests to data,
   changelog, deletion-vector, and index entries itself, and validates every path
   the crate could subsequently open. Each name is validated before the file it
   names is read, so the walk never trusts a name it has not yet checked.
2. **Validate by allowlist, not blocklist.** A referenced name must be a plain
   file name with no path separators, no parent segments, and a restricted
   character set, and it must resolve to the directory the snapshot's own
   structure predicts. A present `_EXTERNAL_PATH` is a violation for this slice.
   Path blocklists lose to encoding and platform variance, while Paimon's names
   are regular enough that an allowlist costs little.
3. **Violation behaviour splits by surface.** Structure evidence degrades: the
   offending entry stays listed, in an explicit unavailable state recording that
   it points outside the table directory and was not read. Query fails closed for
   the whole table: excluding an offending data file would silently change
   results, which the product's correctness rule forbids.
4. **Show the rejected path verbatim, labelled as rejected.** It is evidence read
   from a file the user chose to open, and displaying it is what lets the user
   see what the table attempted.
5. **Symlinks are not separately checked.** Path-based containment is already a
   documented prototype limitation and a release blocker; its fix is
   descriptor-relative, no-follow traversal across the native layer, not a
   per-file no-follow check bolted onto the Paimon path.
6. **Denial of service is accepted and documented.** A file-size pre-check stops
   neither a compression bomb nor a preallocation from a declared entry count.
   Stated plainly: a malicious manifest can abort the process and take other open
   Sessions with it. That is annoyance rather than compromise, it is not a
   release blocker, and it is part of the upstream report.
7. **The upstream report is recorded here and not filed.** Filing publicly on
   another project's tracker awaits the repository owner's go-ahead.
8. **Forking remains the stronger option and is recorded as future hardening.**
   It is not adopted now.

### Upstream report, recorded but not filed

For apache/paimon-rust, against `v0.3.0`:

- Manifest-supplied paths are followed without confinement on the local scan
  path: `_EXTERNAL_PATH` is opened verbatim and parent segments in data,
  deletion-vector, and index names are neither rejected nor normalized, while the
  local operator is rooted at the filesystem root. An embedder that opens a table
  directory obtained from an untrusted party therefore inherits an arbitrary
  file-read primitive. Note the asymmetry with `validate_identifier_name`, which
  already hardens catalog identifiers against the same characters.
- Manifest Avro decoding is unbounded: zstd output has no cap, and the declared
  block object count is used to reserve capacity before any record is decoded.
- Suggested directions: confine the local operator to the table root, ignore or
  explicitly opt into external paths, reject parent segments and separators in
  manifest-supplied names, and bound decompressed size and preallocation.

### Points for `SECURITY.md` when implementation lands

- An opened Paimon table's metadata is untrusted input; reads are confined by
  open-time validation over the pinned snapshot, which is temporal rather than
  physical containment.
- Linked but unused remote and dynamic-loading surfaces of the dependency, with
  the self-imposed call constraints from ADR-0022.
- Accepted denial-of-service exposure from unbounded manifest decoding.
- The existing path-based containment limitation and its release blocker apply to
  this path as well.

## Consequences

- Containment becomes a native-layer invariant with its own tests: an absolute
  external path, a parent-segment traversal, a separator inside a name, a name
  resolving to an unexpected directory, and the clean case.
- Structure evidence gains an explicit rejected state and query gains a
  whole-table refusal carrying a reason. Both are inputs to the route and query
  decisions.
- Containment is temporal, not physical. Do not describe this gate as a sandbox.
  Between validation and read the referenced files can change, which is the same
  documented limitation the current Parquet path carries.
- Opening a table performs a complete manifest walk before the first query. The
  bounds on that walk belong with the route and evidence decisions.
- `SECURITY.md` is not amended by this record; the specification ticket carries
  the text above when implementation lands.
- ADR-0022's release blocker is satisfied by implementing this gate, and by
  nothing less.

## Alternatives considered

### Confine physically by substituting the IO layer

Unavailable. The crate exposes no substitutable IO seam and hardcodes the local
operator's root, so this would require changing the crate.

### Fork or vendor a patch now

Rejected for this slice. It would reopen the dependency policy just settled in
ADR-0022 and create a patch to carry indefinitely, while the gate is buildable in
our own code today. It stays recorded as future hardening, and an upstream fix
may remove the need entirely.

### Exclude offending files and query the rest

Rejected. It returns results that are quietly wrong, which is the failure the
product's correctness rule exists to prevent.

### Refuse the table outright, including structure viewing

Rejected. Showing a malformed or hostile table is what an inspection tool is for.
Reading outside the subtree is what gets refused, not looking at the evidence
that something tried to.
