# P5 logical table reference corpus

This is an **official Paimon 2.1 reference corpus**, outside application/native
row admission. Four first-success temporary warehouses are retained byte-for-byte.
They contain 79 files (14 data, 65 metadata), 97,321 bytes and 46 independently
observed physical rows. The 13 literal Snapshot checks are reader observations,
not a native Query, original P/W, source-completeness or DV qualification.

| Table | Snapshots / physical rows | Reference behavior |
| --- | --- | --- |
| `seq_asc` | 1–3 / 17 | BIGINT user sequence ascending, signed extrema, internal tie fallback, deletes/reinsert |
| `seq_desc` | 1–3 / 17 | User direction reversed; internal tie fallback remains ascending |
| `pk_evolution` | 1–5 / 7 | Partitioned PK, add nullable field, rename/reorder, drop and re-add name under a new field ID |
| `pk_widening` | 1–2 / 5 | A separately observed fourth writer case: nullable `quantity` field ID 1 changes INT→BIGINT |

The first three tables explicitly attempted **no type promotion**. The fourth
case is actual official lossless widening evidence, with active Schema IDs 0
and 1. Its final rows are id 1=`1099511627776`, id 2=`2147483647`, id 3=NULL,
and id 4=`9223372036854775807`. It does not admit application type promotion.
The evolution table's old `retired` ID 4 never returns: the re-added same name
has ID 7; renamed `label`→`display` retains ID 2 and `quantity` stays INT ID 3.

- [inventory.json](inventory.json) binds every exact warehouse file, original
  mode and observed path label. `tables/` contains those bytes without rewriting
  Schema IDs, UUIDs, timestamps, stored options or paths.
- [observed/](observed/) contains the four unedited original Java reports.
- [expectations.json](expectations.json) separates the explicit comparison
  projection from original evidence. It retains literal rows, field IDs/types,
  all options except the absolute `path` routing option, active identities,
  manifest occurrences and physical bytes/schema/rows. The entire
  `officialBatchSplits` list is excluded from the strict projection; the original
  reports retain it unedited. Java independently checks metadata active membership
  equals planned membership on every observation. Bucket-path containment in the
  copied warehouse is checked separately before reading and again by the driver;
  other split fields are not compared by the strict projection. A physical path
  becomes an explicitly declared table-relative mapping. No general payload
  normalizer or fabricated logical winner is used.
- [historical/](historical/) retains unedited checkpoints/verification records
  and non-executable `.txt` transcripts of the original temporary sources.
  These prototypes are evidence, not the supported replay interface.
- [PROVENANCE.json](PROVENANCE.json) binds exact sources, JDK executables, nine
  existing JARs, compiled/loaded API classes, original attempts and replay proofs.
- [immutable-inputs.json](immutable-inputs.json) fences all 126 pre-existing
  tracked Paimon fixture files. They are never fresh-writer inputs.

Stored historical absolute paths are observation labels. Replay does not follow
them. The driver first checks the exact closed fixture inventory, copies those
bytes into a new exclusive `/tmp` tree, and gives only that copied tree to public
`FileStoreTableFactory` with `LocalFileIO`. It binds each selected Snapshot and
its actual schema, compares active per-file Schema IDs, and reads logical rows
and original physical Parquets. Input trees are checked unchanged afterward.

## Replay

Use the existing exact Oracle JDK 17.0.12 and nine-JAR Maven cache. No Maven,
Cargo or dependency download runs:

```sh
python3 scripts/paimon-p5-logical-oracle.py \
  --source-cache /tmp/exact-paimon-source
```

`--source-cache` supplies the exact 48-file inventory from the unchanged PK
oracle; it is verified, never compiled. `--java-home` and `--maven-cache` may
point to other locations containing the **same pinned bytes**. `--output` must
name a new exclusive directory under `/tmp`, outside this repository; omission
creates one. Existing outputs are preserved, including failures.

The default is reader-only replay. `--fresh-writer` is an explicitly separate
public writer recipe in new temporary warehouses. This new unified writer branch
has been statically reviewed but **not executed**; the four original successful
writer observations remain its historical recipe evidence. A fresh run would
compare only named schema/row semantics and inventory its new volatile UUID/time
storage, never replace the frozen corpus or claim byte-identical generation.

| Reference limit | First three combined | Distinct widening case |
| --- | --- | --- |
| Data / other warehouse files | 64 / 128 (192 total) | 8 / 32 (40 total) |
| Physical rows | 64 | 16 |
| One warehouse file / aggregate | 1 MiB / 16 MiB | 1 MiB / 4 MiB |
| Combined JSON reports | 512 KiB | 128 KiB |

Source input is at most 1 MiB, compiled classes at most 8 MiB and combined child
logs at most 1 MiB. Each table has a 120-second deadline; compilation has 60
seconds and a 64 MiB heap. Reader JVMs have a 512 MiB heap. Temp storage and
`user.home` are inside the exclusive attempt. These are reference-tool ceilings,
not native allocation, RSS or original P/W accounting.

The Python driver walks no-follow paths, opens files nonblocking before regular/
single-link checks, bounds reads and enumerations, and refuses FIFO, symlink,
hardlink, output replacement and repository aliases before child execution.
It supplies a minimal environment rather than inheriting Java/classpath/proxy,
Hadoop, AWS or other cloud hints. Runtime classpaths contain only freshly compiled
observer classes and the exact nine pinned JARs. No network/catalog/credential
configuration is selected during replay; the explicit writer uses only a local
filesystem catalog and `Configuration(false)` inside its temporary warehouse.

Canonical and poisoned-environment replay and safety evidence are linked in
provenance. The earlier numeric comparison RED is preserved: Jackson distinguished
an INT JSON node from a BIGINT node although printed values were equal. Literal
loading now uses explicit bounded scalar types; actual rows/schema are untouched.

The 48 source blobs and loaded Java API classes are separate evidence. The prior
partial source archive attempt failed and yielded no qualified source tree;
its zero-extraction history is retained, not relabelled a complete archive.
No source-to-JAR rebuild/signature, native source/payment/ABI, DV application,
application evolution, Preview/Query or complete P5/P6 claim is made here.
