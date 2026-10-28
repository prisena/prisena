# Native HDFS NN transport installation — 2026-10-29

This increment installs an internal pure Rust NameNode Check/directory library.
It does not connect a Host, Tauri or Worker caller or enable HDFS app actions.
Three production Rust files are byte-identical to the frozen V2 candidate.
The exact two-file owner-retirement patch replaces direct shared Arcs with a
private no-Weak/no-raw-handle PaidArc. On its last alias, Arc::into_inner frees
actual Arc backing before the moved DirectoryState/Retained and original permit
drop. The public interface, allocation quotes and RPC behavior are unchanged.
A normal-fixture preparation review found this payment-before-backing gap after
the earlier V2 review; the old zero-finding result is not reused as review of
this correction. `crates/prisena-hdfs-nn/SOURCE.prisena.json` retains their hashes,
original candidate identities, exact Hadoop 3.5.0 schema/implementation references
and the current provider/root-lock binding. The V2 candidate used an older
provider and standalone lock; those historical results are not relabelled as
installed verification.

## Implementation and authority

The leaf directly owns async numeric TCP and checked 20-only mutual GSS/RFC4752
auth-conf, without client Java, native Kerberos libraries, KDC acquisition, DNS,
ambient files, retry or detached tasks. Connection Check sends the connection
context but no application RPC, and does not claim an application acknowledgement.
Directory metadata uses basic `getFileInfo` and `getListing(needLocation=false)`.
Hadoop 3.5.0's located-file method includes block locations even with block tokens
disabled, so it is unsuitable for this Host-only directory-kind probe. The
Reader's single `getLocatedFileInfo(true)` closed-file-witness policy is unchanged.
Application admission of the exact Host metadata method pair remains a later
Host/source-authority change.

The original native caller must provide authorized numeric bindings, current
Connection/Binding/Generation/Root/Access Lease, a deadline started before
queueing/credentials, and actual independent resource and spending ownership.
Mandatory funding callbacks and complete bounded status preflight survive local
future errors through externally retained accounts. One-use listing cursors keep
original scope/deadline/counts across replacement network shares. The leaf guide
records all finite limits and the native aggregate, alias, allocator, producer,
idle retirement and cleanup obligations that callbacks alone cannot prove.

## Checks actually performed

A disposable tracked-source snapshot of application commit
`310c79138b2f0888e6de5b0719e8adc73e1af027` received this increment. Only the local
NN package was added: all 833 existing complete lock package records remain
identical, producing 834 package identities. No registry/Git package, provider,
engine or vault pin changed. Production source and manifest hashes bind this
snapshot separately from any eventual installed commit.

With Rust 1.98.1 on macOS Apple Silicon, offline and locked, actual `check -p
prisena-hdfs-nn --lib`, `clippy -p prisena-hdfs-nn --lib -- -D warnings`, and
rustfmt all exit zero. Strict Clippy applies to this new leaf; controlled-provider
production strict lint is recorded separately by its owner-budget increment.
The selected normal/build graph resolves 48 unique package names on each macOS
target and reaches only the NN and HDFS-contract workspace leaves, with no engine
package. x86_64 graph resolution is not x86_64 compilation or platform acceptance.
The current NN selection requests the checked provider feature, with defaults
disabled; a later combined Host/application graph must be qualified separately.
The commands, actual exits, source and log hashes are retained in the TMP handoff.

No tests, examples, crypto/authentication/candidate functions, sockets, Docker,
native GUI or fault/replay/tamper/stress/sanitizer workload were executed. Original
provider test/testdata files were copied only as opaque tracked snapshot bytes;
the stopped SASL subtree was not copied, inspected or run. Existing runtime
success from another normal client/transport supplies no async Check/listing
result here.

## Installed-source confirmation

After installation on main parent `f9f2847197240327ef70702e81594b80adc68772`,
the actual independent worktree's production `check --lib`, strict leaf Clippy,
workspace Rustfmt and diff checks pass. The complete lock comparison confirms
833 prior records unchanged and exactly one added local NN identity. The
[independent narrow retirement review](hdfs-nn-owner-retirement-review-20261029.md)
closes the newly found payment/backing issue with zero P1/P2 in that correction;
it does not inherit the earlier whole-candidate zero-finding result. Its exact
reviewed listing/transport hashes match the installed source. These checks do
not execute the async NameNode transport.

## Remaining gates

Install an actual original in-process Host controller and precise allowed edges;
implement bounded resolution plus immutable Generation/Root/Entry/cursor
ownership, idle retirement and publication fences. Qualify the new async Check
and complete directory listing on the authorized normal owned Hadoop fixture.
Native keytab/vault positive flow, Reader confinement/private supply/range/final
source receipt, Parquet inspection/Preview/SQL and distribution acceptance remain
separate unfinished gates. All original source, cipher, resource and native
requirements remain in force.
