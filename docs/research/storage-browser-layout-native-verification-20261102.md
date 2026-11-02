# WP14-2 passive remote layout hints — native implementation checks

Date: 2026-11-02. This record covers WP14-2 on base
`b4a2371d1fac7fbe61afb0fbcb6d0db18575d8a5` (HD-10, PR #970), after
rebasing the complete implementation checkpoint. The final local commit and
per-file SHA-256 inventory are recorded in
`/private/tmp/prisena-layout-native-verification.json` on the verification host.
This is implementation and automated evidence, not WP14-4 native acceptance.

## Contract and implementation

[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)
and [CR-5 / ADR-0247](../decisions/0247-carry-passive-layout-hints-in-browser-status.md)
keep layout hints separate from recognition and Open. The admitted native
catalog is shared, and its directory accessor borrows the existing rule buffers.
S3 general/compatible, SFTP and FTPS leases evaluate single-component rules;
Local, HDFS, S3 directory buckets and the legacy path gain no hints. An S3
format with directory RemoteProxy authority is excluded even when another
provider supplies its eligible rule. CapturedCopy still accepts files only.
File recognition retains its original extension-only rule version.

A Prefix raw key from the actual S3 XML parser includes its final `/`.
Matching compares the literal marker plus exactly that delimiter; it retains
the original key for range and withdrawal evidence. This is an adaptation to
the existing facet representation, with no path, percent, case or Unicode
normalization. File/Object, symlink, unknown and unsupported kinds cannot
satisfy a directory marker.

Per-lease evidence survives filtering and window eviction. Accepted range or
completed-view absence can withdraw an evicted marker; unknown, truncated or
overlapping observations cannot invent absence. Capability/lifetime fences
withdraw the evidence, and a rule-version change recomputes from retained rows.
An already uncertain evicted marker still retains a later absence fence, so a
late older positive cannot resurrect it.

The original observation reservation prepays retained rules, marker evidence,
future raw-key replacement headroom and simultaneous publication copies.
The coordinator, acting as CR-5 contract owner, approved the narrow native-only
`BrowserLayoutHint::retained_bytes()` accessor: vector and string **capacity**,
with saturating arithmetic, and no field/serde/schema change. Delivery includes
each retained hint in its accounting. Pending sent statuses and ACK/snapshot
baselines keep their payment across withdrawal or rule replacement until their
actual owners retire. Optional hint funding failure preserves the listing.

## Automated evidence

The shared target was used exclusively under the coordinator's lease:
`/Users/xunixhuang/Source/mine_project/prisena/.claude/worktrees/sb-hd3/target`,
with `CARGO_BUILD_JOBS=2` and `CARGO_INCREMENTAL=0`. No other Cargo/rustc was
running before refreshing this worktree's tracked Rust source mtimes. Build
logs identify this worktree, not the previous checkout. This build mode is not
a product performance qualification.

| Check | Result / scope |
| --- | --- |
| Core, Host and Tauri library check | Passed, locked dependency graph |
| `passive_layout` across Core/Host/Worker | 17 passed: 15 Core, 1 Host, 1 Worker |
| Hint spare-capacity accounting | 1 passed; vector and string spare capacity counted |
| Full Core tests | 1393 passed, 0 failed, 50 ignored |
| Full Host tests | 150 passed, 0 failed, 10 ignored |
| Full Worker tests | 214 passed, 0 failed, 5 ignored; two confinement tests also passed |
| Affected Core/Host/Worker/Tauri Clippy | Passed, all targets, warnings denied |
| Frontend build | Passed; distribution contains no Browser Mock recording |
| Full Bun tests | 2778 passed, 0 failed, 43095 assertions after fixture preparation |
| `wire:check` | 122 schemas and 3 generated outputs current; accessor changes no wire output |
| Host/schema graph | Engine-free on both macOS targets; HD-10 allowed leaf retained |
| Rust format and diff whitespace | Passed |

The focused cases cover B-M1's real loopback S3 XML response with and without
rules (exactly one HTTP request and one credential acquisition in each mode),
B-M2/B-M6 raw names and kinds, B-M3 ambiguity/eligibility, B-M4 unknown or partial
coverage, B-M5 retained/evicted/withdrawn evidence and rule/account lifetime,
B-M7 excluded sources plus unchanged file-rule version, and B-M9 bounded
original-account ownership. B-M10 crosses the actual SFTP/FTPS `prepare_open`
seam and Worker Submit admission: directory Open is refused, there is no new
connection/acquisition, no Worker Job is retained and the adapter is not called.

The isolated tree initially lacked three ignored ordinary Delta Parquet fixture
files, producing two unrelated Bun recording-test failures. The same generator
source and tracked Delta logs were compared before borrowing the three files
from the earlier contract worktree. Their original SHA-256 values, paths and
ignored/untracked status are in
`/private/tmp/prisena-layout-native-fixture-preparation.json`; no tracked fixture
or generator was changed. Final Bun/wire/format/Host-graph results and log hashes
are recorded with the final verification inventory.

## Remaining evidence

The ignored paired first-window measurement is prepared behind
`storage-browser-measurements` and awaits a quiet coordinator-approved slot.
It uses random loopback ports and does not touch the fixed native fixture port.
No claim of first-window or publish-time non-regression is made here.

OpenSSH/Pure-FTPd/ProFTPD protocol fixture qualification, server-side SFTP/FTPS
request counts, combined WP14-2/WP14-3 native smoke, theme/minimum-window checks
and owner acceptance remain WP14-4. Browser Mock is presentation evidence only.
This branch changes no dependency, settings union, vault envelope, Tauri
capability, CSP, protocol schema or generated wire output; HD-10's Host-to-leaf
source boundary and ADR-0248 navigation are retained from the base.
