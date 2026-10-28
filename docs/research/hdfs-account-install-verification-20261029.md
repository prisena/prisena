# Native HDFS account installation — 2026-10-29

This increment installs the final v2 singleton ledger unchanged as
`prisena_core::hdfs_account`, independently after the NN leaf increment. There is
no business IO, native editor/PSHK, registry or Reader caller. The only production
dependencies added to Core are the real `prisena-hdfs-nn` funding interface and
root-controlled `krb5` Host funding contract. The auth adapter is not selected.
Host/schema graph allowances add only the exact NN leaf; no format/engine
allowance or capability, wire type or native command changes.

The installed 37456-byte module's SHA256 is
`6832e23324b2e3f13a6c0e930d9b963e236ffff2ae9b5c41b0f181a0b454d7c9`,
identical to final reviewed `ledger-fixed.rs`. It includes the shared original
physical attempt ceiling, original 16 MiB Kerberos cap, independent preparation
payment, prepaid/warmed Darwin mutex backing and last-Arc-before-control-credit
retirement correction. No older ledger is substituted. Its
[owning guide](../HDFS_ACCOUNTING.md) distinguishes local payments, cumulative
actual spending, persistent baseline, original authority and real producer/reap
obligations. A complete Reader startup quote and actual adapter are not supplied
by publishing the accounting module.

## Checks actually performed

A disposable tracked-source snapshot of application
`310c79138b2f0888e6de5b0719e8adc73e1af027` first received the independent NN
increment, then this account increment. No actual checkout was edited. Package
identities stay at 834; only the local Core lock record gains the two actual
production dependency edges. Every other complete package record remains equal;
registry/Git/provider/engine/vault selections are unchanged.

Actual Rust 1.98.1 macOS Apple Silicon locked/offline production Core `check
--lib`, strict `clippy --lib -- -D warnings`, and rustfmt all exit zero.
`check-host-graph.sh`, forced offline, exits zero for Core, Tauri with/without
embedded assets and schema-export on both macOS targets. Cross-target graph
resolution is not cross-target compilation or native acceptance. Commands,
actual exits and compiler-log hashes are retained in the TMP source handoff.
No dead-code lint waiver was added for the public internal module. Strict Clippy
here checks Core; controlled-provider production lint and its requested-layout
budget proof retain their own separate frozen records. Changing a module path
and selecting new eventual real callers requires current source/cohort review;
no earlier whole-application or runtime result is inherited.

No candidate function, allocation/account operation, mutex/Arc runtime path,
authentication, socket, Docker, test/example, native app or stopped validation
workload was executed. The source snapshot excludes spikes, including the
forbidden stopped SASL subtree. Upstream provider tests/testdata were copied as
opaque tracked bytes only and were not inspected semantically or run. This
source/compile result supplies no actual account-zero, cross-process budget,
resource cancellation, source or HDFS app acceptance.

## Installed-source confirmation

The actual independent worktree received this increment on main parent
`ac2427d1a8f8b26e946fe3d0f65bea1e5f7d448d`. Its exact module bytes match the final
reviewed v2 source. Actual installed Core production `check --lib`, strict
Clippy, workspace Rustfmt, diff and complete Host/schema graph gates pass.
The new lock comparison preserves all 834 identities; only Core gains the
`krb5` and `prisena-hdfs-nn` edges. No other complete package record changes.
These are compile/source/graph checks; no account operation or native role ran.

Remaining application/native/security gates stay in
[the HDFS implementation plan](../HDFS_IMPLEMENTATION_PLAN.md).
