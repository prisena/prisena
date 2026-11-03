# Closed Host blocking-runner verification

This HD-13a checkpoint follows `21c2617c`. It adds a bounded runner and
actual task-retirement mechanism, not a Source/Open/Job caller, credential
acquisition, Reader success, private supply or native acceptance. There is no
production constructor for `NativeReaderJobCapture`; `dispatch(None)` returns
Unavailable before payment or task construction. The native work body also
returns Unavailable until the real execution adapter is connected. Unit probes
are private `cfg(test)` inputs, not native source grants.
The source-bound unit and strict checks below passed on 2026-11-03. The
[Reader contract](../HDFS_READER.md) and
[original accounting contract](../HDFS_ACCOUNTING.md) retain their separate
startup, source-admission, private-supply and native gates.

## Selected runtime and original payment

The existing application-wide HDFS runtime remains a closed current-thread
Tokio runtime. Its Builder now fixes `max_blocking_threads(4)` and accepts no
external Builder/callback. Its existing dedicated thread continuously drives
IO/timers and the original Check/discovery supervisor. Reader blocking work
uses this runtime's own pool; no new per-Reader std thread, Runtime, Root account
or global credit pool is created.

The private registry bounds queued, running and not-yet-joined work to four
fixed slots. Tokio's queue itself provides no backpressure, so the registry is
necessary even with the thread cap. It owns one original persistent payment for
its actual Arc, mutex, Notify, fixed pointer slots and cancellation snapshot.
Every admitted Job supplies its own runner task and **separate queued-operation
share** before construction. The existing late-value queue share remains
independent. The global 32 queue / 64 task / 4 Reader and byte limits do not grow.

`selected_runner_bytes()` measures the actual closure constructor, concrete
`RunnerState`, ownership guard, control Arc/result mutex/JoinHandle slot,
notification backing, thread-affine bridge context, fixed bridge future,
requester future and retirement-value storage. The actual source-fixed closure
and bridge are checked against Tokio's 2 KiB debug boxing threshold before
dispatch; release's larger threshold does not create a new allowance. There
is no external generic future or caller byte quote at the bridge. Measurable
application storage is not renamed a Tokio residual.

`NativeReaderStartupHold::check_runner_layout` verifies the exact original
correlation/account, live admission, task/queue claims and sufficient requested
runner bytes (excluding the Permit's own bookkeeping). It runs before control
Arc/Box/queue creation. The actual fixed Box is then created under that same
original payment. The closure captures only its private control handle; a
mutex-protected, one-use claim transfers the original Box into the running
guard. A queued cancellation can therefore retire an unclaimed Box without
allowing a later closure to perform Source/Reader work.

The native connection thread's actual closure and explicit boxed driver-loop
future are measured from the same private constructors and prepaid before its
existing thread is created. No caller-provided runtime or callback is introduced.
These are requested-layout accounting claims, not heap/kernel/RSS bounds.
The selected Tokio/allocator/system residual remains explicit in ADR-0252.

## IO, vault and thread-affine bridge

The bridge capability exists only inside the actual blocking closure. It binds
the same runtime ID and current thread, checks original admission/deadline and
cancellation before/after its source-fixed `Handle::block_on` future, and cannot
be cloned, sent or decoded. The original `HdfsHostRuntime::block_on` nested-call
rejection is unchanged.

The original native vault path remains `tauri::async_runtime::spawn_blocking`
through Tauri 2.11.5's global RUNTIME, not the current HDFS Handle. Its actual
producer/hold ownership is unchanged. Four Reader supervisors therefore do not
occupy that executor. The HDFS IO-driver thread must remain alive while they
wait for preparation; Handle::block_on does not drive current-thread IO/timers.
No same-pool downstream blocking preparation is added by this slice.

## Actual join and last-free boundary

The registry owns the sole JoinHandle. Requester Drop only signals cancellation;
it cannot detach the handle, release original payment or assert join. The same
IO driver continues polling the original handle after requester cancellation.

The running guard destroys the real Box and all its captures **before** setting
the local-retirement signal. The registry independently observes and consumes
the actual JoinHandle, then removes its slot. A local-retirement signal alone
is not task completion. The last private ControlArc deallocates Arc backing
before its value Drop; that Drop destroys its mutex, notification and waker
owners before creating Core-owned `ReaderRunnerJoined` and consuming the
original payment. A late requester control can conservatively keep payment
after join until its actual last Drop, but does not keep the registry slot.

Runner join evidence now lives with the actual Core producer. The unconstructible
Host prototype is removed; no public factory accepts an arbitrary JoinHandle and
correlation echo. Physical ReaderProcessReaped and authenticated Format alias
release keep their distinct original owners and facts. A real infrastructure
task join is not a Reader-reap, source-publication or successful read receipt.

## Submission panic and actual fault drain

Tokio 1.53.1 `blocking/pool.rs` may enqueue a task and then panic on a failed OS
thread creation before returning its JoinHandle. Panic text or a missing handle
does not prove no task exists. The candidate marks submission possible before
that call, closes admission on ambiguity, and immediately cancels **all** admitted
controls. It does not stop the IO driver merely because the registry is faulted.

An unclaimed paid Box is taken back and actually destroyed under the control
mutex protocol; a subsequently scheduled handle-less closure finds no work.
An already claimed Box is canceled through the live bridge and its actual
retirement is observed. Known handles continue to be joined normally. A fault
is reported to the outer owner only after known joins and every ambiguous
application capture's retirement. The subsequent Check/discovery/vault drain
still runs with IO alive before actual Runtime teardown.

The unobservable handle's original debit remains quarantined: destroying its
application capture and tearing down the runtime is not relabelled as observing
that individual JoinHandle. Queued empty stubs cannot perform Reader/preparation
work; their remaining runtime ownership follows actual runtime/handle teardown.
Thus retained debt is not used instead of canceling and draining real work.
No timeout invents zero. Unexpected owner loss still retains unproven obligations.

Normal shutdown first closes admissions, cancels and joins runners while IO is
driven, then joins Check/discovery and retires the runtime. The native runtime's
last-owner fallback also drives cancel/join on its owning blocking thread when
needed; it never calls shutdown_background as proof of task retirement.
Wrong-context or still-unproven destruction keeps the actual original owner
rather than claiming a successful shutdown. Existing C1 configuration/lifecycle
has changed and needs its later native regression gate.

### Runtime Drop context correction

The initial `41d391b2` static candidate missed zero-runner, already-joined and
failed-registry initialization paths: they could execute Tokio Runtime Drop
inside an asynchronous task. The revised constructor first puts the created
Runtime and original persistent payment into the same native owner. Registry
failure therefore follows the same Drop boundary as a fully initialized owner.

Before taking any Runtime, registry or payment, Drop checks whether blocking
retirement is allowed. A current Handle alone is not a refusal: legitimate
Tauri `spawn_blocking` threads also have one. The selected public preflight calls
`Handle::block_on(std::future::ready(()))` under `catch_unwind`; it drives no IO,
source work, task or new thread. Tokio 1.53.1 `runtime/handle.rs:342–375` delegates
to `context/runtime.rs:35–74`, whose actual nested-entry check distinguishes
asynchronous execution from a blocking thread. A caught entry rejection retains
the still-intact Runtime, registry and original payment. It never catches a
partly executed Runtime destructor or uses a ready future as join evidence.
An already-unwinding thread with a current Handle conservatively retains the
owners without causing a second nested-entry panic.

A matching current runtime ID is also refused before the probe: otherwise a
blocking task that owns its own Runtime could pass the ready check and then wait
for itself during Runtime Drop. This guard also conservatively retains a Runtime
under a manually entered Handle to that same Runtime, because public context
APIs cannot distinguish those cases. Normal native ownership runs on the
separate IO thread; Tauri's external blocking runtime has a different ID and
still performs actual retirement.

The normal panic hook remains installed and may print the expected nested-entry
rejection even though it does not escape Drop. No global hook is replaced. The
original Runtime quote includes the exact probe closure, ready future, current
Handle/result, catch result and backing of the fixed static-string panic payload.
The pinned Rust 1.98.1 `std/src/panicking.rs:655–684` uses `StaticStrPayload` and boxes the static
string reference; the message bytes are not copied into a new String. The
selected runtime/panic implementation residual remains distinct from these
measured application values.

Allowed synchronous and real blocking contexts still drive pending cancel/join,
destroy the actual Runtime and only then return its original payment. The
existing public `HdfsHostRuntime::block_on` nested-entry rejection is unchanged.
No background shutdown, timeout refund, new reaper thread or Source constructor
is introduced by this correction.

## Source-bound checks

Eight unit groups use the real selected runtime and actual Tokio joins with paid
probe captures: no-source/one-less refusal before submission; four simultaneous
blocking runners with progressing IO timers and a separate vault-like executor;
fifth-runner refusal independent of a retired Reader count; requester cancellation
and shutdown; task panic; owning-runtime Drop; and before/after-submit ambiguity
that still cancels/joins known work and quarantines the missing handle. Related
cases share groups. Deliberately retained fault debts run in isolated instances
of the same test executable, not Reader processes.

The two additional groups exercise actual nested asynchronous Drop with an
empty registry, an already-observed real join and a real registry funding
failure; they verify retained original payment in isolated test processes. A
fourth isolated case drops the owner from its actual own blocking pool and must
retain without self-joining; a fifth records the conservative own-Handle-enter
retention boundary explicitly.
The empty case is the direct regression
`outer.block_on(async { drop(HdfsHostRuntime::new().unwrap()) })`.
Positive cases cover ordinary synchronous Drop, an entered outer Handle, and
real `spawn_blocking` on both current-thread and multi-threaded Tokio runtimes,
including active-work drain and registry initialization failure. Those cases
must actually return their original payment, rather than leaking every owner
with a current Handle.

The complete candidate was reviewed along payment/ownership and specification
axes. The initial `41d391b2` payment review reported no P1/P2; the specification
review found the Runtime Drop P2 described above. Both reviewers then examined
the exact `cbf4910a` correction and reported no remaining P1/P2. Compilation,
tests and strict checks required no further Rust or assertion changes.

### Exact source and executable evidence

The reviewed candidate manifest is
`prisena-hd13-closed-runner-context-fix-candidate-20261103.json`, SHA-256
`cbf4910a37da5ea9505e15e96da13031563cd3f996d79b19887ac81ef6d86acb`.
All nine Rust files below retain those exact bytes; this verification prose was
updated after the checks. The temporary regression probe was removed, and all
ten candidate hashes and modes were restored before final candidate tests.

| Rust source | SHA-256 |
| --- | --- |
| `crates/prisena-core/src/connection_registry.rs` | `65398afda15337c0edf7ac891094bcae172cb6933f4791c78b521b81fcb4d13a` |
| `crates/prisena-core/src/connection_registry/hdfs_access.rs` | `bff50862bf413eed48a0aaf1ac6b17f2fc289cdb2d771b0791768defbc85de0f` |
| `crates/prisena-core/src/connection_registry/hdfs_access/reader_runner.rs` | `4191db71a1500b6902bac1848c5a946bbadcd67b7c85092b3fc79fff8a2652e2` |
| `crates/prisena-core/src/connection_registry/hdfs_access/reader_runner/tests.rs` | `57e06e20df5b49ecb250c8877d8971cf202ed78d3428fc32bf9d3143de1821b8` |
| `crates/prisena-core/src/connection_registry/hdfs_access/supervisor/runtime.rs` | `5ade374781d57e809be1b3cc398ecdd03496768cd391bc32331ff76b32003674` |
| `crates/prisena-core/src/hdfs_account/reading/startup/native.rs` | `b0d5d64086d83ca77d1b72f5886d6c6454d1ddeed79045d9cb04465c57c1b55b` |
| `crates/prisena-core/src/hdfs_account/reading/startup/native/tests.rs` | `ec4acb270612853eab175ec48b8931189b3f3f5c08d7a900b87294a6207f9ccb` |
| `crates/prisena-format-plugin-host/src/hdfs_reader_startup.rs` | `0ae24c00b5da06163024752a0e12b8ceb19ae3d0da01c2b2b0549d8a650f5337` |
| `crates/prisena-format-plugin-host/src/hdfs_reader_startup/retirement.rs` | `ed85a53922f1a8b25d895c113470eb4fad3f87353973c63633d4db7583ebc378` |

The executed verification manifest is
`prisena-hd13-closed-runner-verification-20261103.json`, SHA-256
`aee3eef904ad23525044bf7d59539c8ff27873384febe728325cf3b992fb9b6e`.
It records exact commands, source overlays, log hashes, raw child exits, archived
executables and the unchanged candidate after restoration. This is local unit
artifact evidence on the selected Rust 1.98.1 / Tokio 1.53.1 cohort; no paired
application/Worker or native acceptance is implied.

The P2 red/green run used one identical test-only probe (SHA-256
`ad14f0992c48fd1f98081bfe0f5b6146e75e5279eb136d00719d4ea3d5302c02`)
and the same exact-filtered Cargo test command in separate test processes:

- **RED:** the archived original `41d391b2` Runtime source, SHA-256
  `f0cc53f037f9a4c052eac0a37e72b991fdfca4bb232206ca4a6c7b7657fbc6a0`,
  compiled successfully and actually ran one test. It failed with exit 101 at
  Tokio `blocking/shutdown.rs:51`, through `HdfsHostRuntime::drop` at original
  `runtime.rs:110`. This was the target Runtime Drop panic, not a compilation,
  setup, timeout or disk-stop failure. The preserved 182,660,096-byte test
  executable has SHA-256
  `476680cf22f4378512f886ba37ea7dafbdd675bf8287fa0ad02aef5bd0d6b2e9`.
- **GREEN:** the exact corrected candidate ran the same probe with one passed
  test and exit 0. The existing hook reported the caught nested-entry preflight
  panic; no Drop panic escaped and the actual original owner remained paid.
  The preserved 183,496,368-byte executable has SHA-256
  `ff16f85647287a6bcdcbd9674e1169ee3511064a7c6ada0d37a73af445d10872`.

After removing the probe and verifying every candidate hash/mode, the final
Core test executable had SHA-256
`9989e2f236b80b06b8169563615b26a0ce65029c32ae99e8ae57364ba01237fe`.
The eight runner groups passed. Seven isolated mode replays (`before`, `after`,
`empty`, `joined`, `registry-failure`, `same-pool`, `own-enter`) then recorded
their actual child exits separately; all were 0. These repeats capture raw
process-exit evidence, not seven additional independent feature gates.

### Completed scoped gates

| Gate | Result |
| --- | --- |
| Core and Host library check, locked | Passed |
| Runner unit groups | 8 passed, 0 failed |
| Native startup original-account regressions | 6 passed, 0 failed |
| Retained-source ownership regressions | 7 passed, 0 failed |
| Existing closed-runtime regressions | 2 passed, 0 failed |
| Host startup guard retirement regressions | 2 passed, 0 failed |
| Core and Host all-target Clippy, warnings denied, locked | Passed |
| Workspace format, HDFS source inventories/exact patches, diff check | Passed |

These are 25 final-candidate unit tests, plus the separate minimal red/green
probe and raw child-exit replays. Checks used the existing shared target with two
build jobs and incremental compilation disabled. The 15 GiB stop boundary was
not reached (minimum observed 17.130 GiB); no cache was removed or target created.

### Remaining boundaries

The required full feature matrix remains pending for the final combined scope.
Native C1 regression is still required because the closed runtime configuration
and shutdown changed; native Reader C2 is also unverified. No native UI, external
fixture, actual credential vault or actual Reader was exercised in these checks.

Positive startup qualification still lacks the complete selected platform and
pre-creation census/payment path. `NativeReaderJobCapture` still has no producer,
and the native body remains Unavailable. Real Source/Open/Job admission, unique
post-Hello authentication, narrow preparation, private supply and Reader receipt
composition are not completed by this checkpoint. SDK/protocol source and alias
release integration keep their separate gates. None of these unit results opens
a production constructor or changes the original resource ceilings.
