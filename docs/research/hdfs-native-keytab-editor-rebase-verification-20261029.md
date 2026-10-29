# NativeInput rebase on the current Reader stack

The complete36-file NativeInput source from Draft877 head
4fc568c4627ee68728570244dadd007f5c51486f is reconciled onto the current pure-Rust
Reader/NN/Parquet stack, parent fa3da23b2c0539c6bea3de45558589b88aac4191.
It produces33 changed files because existing auth/lock/graph additions are already
present. This is source integration; the user's deferred test-vault setup and
positive native credential acceptance remain unchanged.

The frozen source preparation base is548532d0f9b59d4ba1ddfe302cd35ea28d3786a6.
Its full parent patch SHA is
4548dc1771c63b13a15a6b68d79f5ea22d5176b447d04a5b0fbcced37b15f743.
Six original conflicts were resolved explicitly: current Core auth dependencies,
all Core exports/public credential module, exact Host graph allowance, Changelog,
current auth source guide and Build guide. Installation on the subsequent
Parquet commit found only a Changelog context conflict, resolved by preserving
both entries. All other32 resulting files matched the exact reconciled source.
Current NN account/purpose and its tests remained byte-identical, as did current
capsule/range/private protobuf sources and all834 locked package identities.

## Actual complete-tree checks

Rust1.98.1, locked/offline, jobs1/incremental0:

- Core production check0; log SHA
  453e13b8ac44acbf244ff7a1f14a41cb7c902e55e7ebef644d45a86598f6f3e7.
- Actual macOS Tauri production --lib check0; log
  ecceb17b315ffb0eb32a42d2b83ab21f200289b32e4aeb3769a03756843a7777.
- Embedded-asset Tauri `tauri/custom-protocol` check0; log
  d51fd6951fed97b14af4813445123ec4c306f9acb4c908e9f3859c61f370688a.
- Core/Tauri strict Clippy0 with -D warnings; log
  a104608339b3efff30ed1c5ea58ce3264c8f6029cc53d21650969303405a9c9b.
- Canonical full wire:write0, then wire:check0. All101 Rust schemas and both TS
  outputs are current. The generated mutation schema/types/validators exactly
  match the reconciled outputs; none was manually edited. Generation log
  575f5f1575528b4fc0c1f61866cb9a6f56521ba92563c84057e6d443ba2750db.
- Frontend build0; log
  c2c9865aa8c7a6731ebc1a762eea2dcc4611cb0a536398896f4141cb8106e42b.
-32 nonsecret frontend/config/API tests pass; log
  66dd1befb5f8c4e8946a22569a6c14ed55a1a54c0d127ef52e5d91f6c3cd3976.
-7 Core HDFS settings/mount/migration tests pass; log
  217ae5ad8fc55a83a9c32c883cbde3019a2040762336f36534051215e2e1e1b2.
- All8 Host/schema graphs remain engine-free on both declared macOS targets.
  Nine changed Rust files pass rustfmt; diff whitespace checks pass. Root lock
  is byte-identical. No dependency/source pin or Tauri capability is broadened.

## Frontend presentation only

Browser Mock checks show the HDFS configuration fields, explicit endpoint and
service mappings, native-only import explanation and unavailable-reading label
in system, light and dark modes. CSS viewport960x640 and actual configured
minimum400x270 were checked. At the minimum the optional Bottom Panel was
collapsed and the long configuration scrolled to the visible Cancel/Import
controls; the existing layout temporarily hides the secondary sidebar.

The test restored system theme, viewport and panel preferences, canceled the
empty new-Connection form and closed its temporary tab/server. No keytab import,
vault setup/password, connection save, native picker or authentication occurred.
Browser screenshots are presentation evidence only; they do not verify native
secret entry or application HDFS access. The earlier finite NativeInput record
keeps its complete original body with a separate scope preface.

Host acquisition supervision, real source/current-authority admission,
authenticated original cross-role funding, Reader producer/final receipt,
physical owner/cfg/layout and native directory/Parquet/Preview/read-only SQL
acceptance remain open. The existing NativeInput Draft stays unaccepted; no
weak/default-key or synthetic-vault bypass substitutes for the deferred manual
gate. No client JVM/MIT/WebHDFS or stopped protocol/fault/replay/tamper/stress/
sanitizer workload ran.

## Safe import errors

A follow-up Standards review found that import IO, kind/size, changed-file and
strict admission failures all became the unrelated invalid-fields message. The
source now preserves four fixed, sanitized categories through the existing
command-error code path and supplies actionable catalog copy. No selected path,
actual principal, bytes or provider chain leaves native code; the private enum
is not serialized and the wire schemas remain unchanged. The original no-follow,
length/EOF, pre/post metadata and zeroizing ownership rules are preserved.

The original review found one P2 Standards issue, now resolved by a separate
read-only fix review; the Spec review found no actionable issue in this slice.
The new checks actually performed on the corrected source are:

- Core and actual macOS Tauri production check0; log SHA
  d7a3d52a76f697fe54f23cdab5acdbeea63a623667cbf507575ba93088df1154.
- Strict Core/Tauri production Clippy0 with -D warnings; log
  e471d433a2a2395f4d4288ad9af22ebdd67f1c81883cf20f607c8357cb256171.
- Four targeted Tauri unit tests pass. They use fixed enum values and zero-filled
  ordinary temporary files only; they invoke no principal/keytab parser, native
  sheet, vault or authentication. Log
  7a8c123d3df58aa21824cb8a680cfe8e78f225a280df2d4ee39d0abde67a45fd.
-21 affected frontend tests pass; log
  cdb1c1a39f213bfc57313d62e4f24922256af6d55691b31f12e54acf6ad45b10.
- Frontend build0; log
  bd86d9f99c38f2e2bfc7035cba438e32c18bea406d4804219a0db6d82d856770.

Canonical wire:check again exits0 (log
e1c8409db409ef2a42c7c242d95ce95d9f8f0fb837d6f04856ebd583fd0adb22).
Cargo.lock, bun.lock and Tauri capabilities remain byte-identical.

These tests establish fixed error mapping and file-boundary behavior, not native
credential interaction, source/protection qualification or application access.
The same deferred manual vault gate still applies.
