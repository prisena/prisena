# Per-Job Reader range grant — staged verification

This slice is stacked on service-capsule Draft PR892, commit
`aa2a20126e46975d4b8013ba7b6afd06277df7c4`. It installs concrete private protocol
and ownership code; no application source is accepted or read by it. Native
credential Draft PR877 and the user's deferred vault setup remain unchanged.

## Actual protocol and lifetime changes

The fixed492-byte native ReaderRangeGrant retains full startup correlation,
independent domain-separated Job/Worker/source identities, original frozen
revision and validity. SupplyReaderRange is a distinct Job Channel control,
never a WebView DTO, S3 credential supply or retained Session-source authority.

The authenticated Job channel claims the SCM_RIGHTS descriptor before ordering,
foreign-Job or admission refusal. A known original Job consumes its one attempt
even on refusal; malformed/stale requests cannot retain rights for a later
successful retry. The descriptor is checked as an AF_UNIX stream. Move-only
PendingDescriptorLease→DescriptorLease→Client replaces arbitrary raw-FD
attachment. Real runtime Job/Worker/source identities are compared independently
of the supplied frame, with terminal/cancel/revision/current-source checks.

Runtime still ends in the fixed refusal `Reader range source admission is not
installed`: no native HDFS retained source/readiness/witness/shared funding
adapter exists here. No success controller, anonymous payer, final Host receipt
or row/source authority is fabricated. ReaderFunding still has no implementation;
RangeAuthority's independently owning Send+'static hold remains preserved.

## Source and descriptor identity

The original13-file reviewed patch SHA was
`4702a415c79d2ea88ea4af95c416334ba518bd25c63f14a47155cc3975a13fd6`.
Its source review reported zero P1/P2, SHA
`3b9af593c0474b8b2f75c9920830a41a41d81bbadc907d33a319892c0604b02a`.
The incremental patch over the capsule has SHA
`4650b18ce4fbbae14590bbed968807d31490f774dda9ab7d503e080ddcbfc76d`;
source index `3982448a40d59e1023af7f5fcfeed2709a355d6b0b77b06b933bf707ebdfd80b`.
Actual installation matched12/13 before and after identities; the sole difference
is BUILD's later capsule verification wording, preserved by contextual apply.
All code matches the indexed combined candidate. Both contract exports and the
owning RangeAuthority documentation remain intact.

Actual production compilation ran protoc33.4 and enforced the new descriptor
pin `0e634ccfd4bb239f1594f3465850f9eeaa4dc1987887e679270879a3f3e9509d`.
Generated output and a separate source-algorithm calculation agree on combined
build identity `990136353d0f1795`. This changes Host/Worker compatibility; old
native binaries are not accepted as this new cohort. No actual rebuilt native
Host+Worker bundle or Reader launch is claimed.

Known protobuf supply re-encoding is808 inner/822 outer bytes under its1024-byte
known-message bound. Discarded unknown fields are not counted by re-encoding;
the raw outer64 KiB cap remains, and strict raw supply qualification is pending.
The one-inflight8 MiB range/64 KiB control bounds,16 MiB Kerberos/128 MiB Job/
256 MiB aggregate,4 Reader and64 task limits remain unchanged.

## Actual installed checks

Using Rust1.98.1, locked/offline, jobs1/incremental0 and the existing guarded
application target:

- Contract/WorkerRuntime/SDK/Host production --lib check0; log
  `ee077696c67d68c07b530d61dcf986d2aa71c72e392ba39639d7f3ebd34d0c23`.
- Strict Clippy for those four primary libraries plus selected actual default
  Parquet/Query/Generate Worker --lib/--bin, defaults disabled, -D warnings:0;
  log `0abfe9c6f62c1fe29ce0f44185c9ffac5b83b1c100c65818e3c1ea6f12bce37b`.
- Both added nonsecret positive contract tests pass,56 filtered: fixed complete
  grant/independent native identity and widest known protobuf/descriptor size;
  log `feb132520e6604dde3a1667001b44b35bc198e87b5f130484a4373bc16f224ba`.
- All eight changed Rust files pass rustfmt with skip_children; diff check passes.
- TypeScript generated outputs match existing schemas. This slice introduces no
  WebView schema root/field; protobuf generation is the private contract gate.

The disk guard did not fire during the three successful check/Clippy/test processes. Before the first
check an attempt refused to start below its guard, with no compiler dispatch.
Only owned rebuildable old library/object caches were subsequently removed;
source, logs, LLVM/bitcode evidence, executables and app bundles remain. Logical
removed cache sizes are not claims of physical space reclaimed. The resource
floor was not lowered.

The additional Host/schema metadata compilation was interrupted by the disk
guard after26 seconds; Cargo exit -15, wrapper99. Log SHA
`c252cb21261afcad5ab1bd41a2be41584bb9757a7e8223ac3b61b7abd7ce1ab5`.
That historical attempt is incomplete, not a pass or a compiler-error diagnosis. Minimum observed free
21,541,634,048 bytes triggered the unchanged20 GiB+64 MiB guard. No source fix or
floor reduction followed. The separate eight Host/schema dependency-graph selections all pass; their log
SHA is `8f2eb30850c6b1ba87fd0732a4a23e5f94055616e3fb1e7c846f34cb8c14fb8d`.
Cargo.lock is byte-identical to the capsule base, retaining834 package identities
and SHA `332310f547188e08aacda549a0307a7b33f37dba9b4874ff88eb8a48d7bd2d18`.
After the owner explicitly requested cleanup of unused worktree targets, an
idle Cargo target was removed under exclusive Cargo lock with no open files.
Its worktree source/status/HEAD remained unchanged. About156 GiB of actual
space was recovered; the original resource floor was preserved.

The actual combined-source Host/schema production check then completed0, log
`819c368811fdd28f33a4b9ed4b154417c53a6c2f9df1898d09910be69633e82d`.
The full linked `bun run wire:check` also completed0:101 Rust schemas are current
and both generated TypeScript outputs match. Log SHA
`e1c8409db409ef2a42c7c242d95ce95d9f8f0fb837d6f04856ebd583fd0adb22`.
Neither resumed process hit the disk guard. The earlier interrupted receipt is
preserved and is not rewritten as a pass. Final source/format/diff checks are
recorded separately. A rebuilt native bundle/workflow remains unverified.
No provider tests/examples, authentication/runtime/network/Docker or stopped
fault/replay/tamper/stress/sanitizer workload ran.

## Activation and adoption remain open

The genuine retained HDFS source and complete original witness/access vector,
native current authority/readiness, authenticated original local+aggregate
cross-role funding, pending physical FD/IPC payment, private credentials,
actual Reader producer and complete startup quote, confinement/Hello/Stop/reap,
final NameNode/source fence and current-authority Host completion receipt remain
absent or independently unqualified. Bytes/Arrow last-alias funding, original
registered async Parquet scheduling and its copying handoffs also need concrete
implementation and verification. No whole-file staging or new global payer is
permitted by this contract.

Keep the stack Draft. Directory browsing, single-Parquet inspection, preview,
read-only SQL and full native positive-credential acceptance are not complete.
