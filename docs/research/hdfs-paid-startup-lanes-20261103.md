# Private paid Reader startup lanes

This checkpoint follows `cb36cc6fda279fb2bc7e327c0cbf916d3fdb9ba1`. Its scoped
A/B/C/D checks passed on 2026-11-03, including separately authorized local socket
and read-only sysctl checks. No native application, external HDFS fixture,
credential vault or Reader process was exercised. The
[CP1 checkpoint](hdfs-native-startup-qualification-ownership-20261103.md)
keeps its separate evidence. Successful native qualification, complete price,
Source admission, concrete Authority/Supply/Delivery and real execution bridge
remain Missing. This checkpoint adds no Auth, SDK, protocol or later-Job route.

## One private physical owner and the same original payment

Both `verify_hdfs_reader_startup` and `execute_hdfs_reader` use the same private
`ConfiguredStartupLanes`. It takes an exclusive borrow of the earlier
`UnspawnedReader`, whose actual `A::Permit` remains independently owned. There
is no second reservation, amount/balance echo, default payer or successful
qualification factory. A missing Permit is refused before the platform helper.
The production Platform implementation is fixed; fault injection remains a
private test seam.

The original guard stays declared before the executable/path and fixed frames.
Moving it into a later lanes object would let it retire too early on error.
Instead failed creation destroys all actually created endpoints, then the
caller's remaining locals retire, and only the original outer guard can report
local retirement. The borrow cannot escape the physical operation or be cloned.
The two flows retain their existing nonblocking choices: control in both paths,
private supply additionally in the read path, with range and child flags intact.

After all capacity checks, spawn consumes the typed six-end owner. All array
unpacking and validation precedes the native spawn. Positive pid return is
followed only by fixed, infallible field moves into `ReaderProcess`, including
one `take` of the same original Permit; no callback, allocation or new check is
inserted before that owning guard. Its later wait/group/close rules are unchanged.

## Fixed capacity model and bounded checks

The private candidate checks the controlled stable-administrator cohort:
Darwin `27.0.0`, macOS `27.0.1`, arm64/64-bit, with both `c_int` and `socklen_t`
exactly four bytes. Runtime version/machine strings use bounded 32-byte stack
storage and exact NUL-inclusive equality. SDK 27 is the recorded source basis,
not a runtime SDK attestation. Unsupported or unrecognized inputs have no fallback.

The two read-only default OIDs must return exactly one four-byte native integer
equal to 8192. They only check the fixed precondition; their observations never
select a new size, price or allowance. Every one of the six unique endpoints
must initially report `SO_SNDBUF` and `SO_RCVBUF` equal to 8192 with four-byte
returned lengths. Only fixed 65536 settings are applied. All twelve final values
are checked after all settings, so both ends and possible setting-order effects
are observed before descriptors or protocol bytes can leave the owner.

On success the bounded sequence is three pairs, twelve initial option reads,
twelve fixed settings and twelve final option reads, plus seven default checks
of two OIDs each. Three separate cohort string reads are not part of those
fourteen default reads. Original cancellation/deadline checks surround creation,
reads/settings and spawn preparation; a synchronous syscall does not gain a
new deadline or turn cancellation into retirement. No retry/grow/top-up path exists.

The nominal capacity model is
`6 × (max(8192,65536) + max(8192,65536)) = 786432` capacity units. This is neither
a complete startup invoice nor a kernel-memory/RSS bound. A positive capacity
readback does not grant original money or platform qualification.

The reference [Apple XNU source](https://github.com/apple-oss-distributions/xnu/blob/ac9718fb1af618d5ce8678d0dc6e8a58f252216f/bsd/kern/uipc_usrreq.c#L917-L950)
uses `u_int32_t` and `SYSCTL_INT` for these defaults. It has not been established
as the exact installed Darwin 27 kernel. SDK/header hashes, primary-source links
and this limitation are recorded in
`prisena-hd13-paid-lanes-platform-source-20261103.json`, SHA-256
`1a22a004bd2b7f1657351d61e1c41b464b1a80f17ab5c6eb69794964f0e275e0`.
Actual four-byte native replies and the current cohort were observed in scope C
below. That observation does not establish an exact kernel-source match or a
complete platform qualification.

The cohort assumes administrators do not change global defaults across the
precheck/create interval. Before/after checks can detect some changes but cannot
remove TOCTOU or transient ABA. A larger state already created after a concurrent
administrator change cannot be called prepaid merely because it is later closed.
No observed size increases the invoice. Arbitrary concurrent configuration
mutation is outside this controlled cohort; stronger guarantees stay unavailable.

## Distinct descriptor and retirement facts

The six endpoints have separate logical capacity obligations. Three temporary
spawn-source duplicates and three fixed child aliases add descriptor ownership,
not another buffer allowance. Child standard streams add three FDs and the child
validation adds one temporary FD. Host 9 plus child 7 can overlap: 16 is a bound
on these explicitly listed source-visible startup slots, not opaque spawn/kernel
internals or the later Delivery's complete FD set.

Duplication and all ten file actions remain bounded and individually owned;
failure drops successful duplicates and endpoints under the original payment.
The selected SDK's nonzero spawn return proves no child. A private SpawnAttempt
marks possible native submission only immediately before the actual call. A
zero return with an invalid/nonpositive pid, or an unobserved unwind after that
mark, retains the actual original Permit before any report.

Unknown identity uses mandatory `record_unknown_process_identity` with a
`ReaderProcessIdentityUnknown` value that contains correlation and **no pid**.
It neither claims a child exists nor claims no child exists. There is no default
success implementation and it cannot authorize signal, wait or process lookup.
`record_unresolved_process` receives only an observed positive owned pid/group;
the former numeric-zero fallback is removed. No unknown path reports pid 0.

Production uncertainty is defensive: supported SDK success should return a real
positive pid; invalid success or a newly introduced unwind cannot be relabelled
no-child. The cfg-only Unknown/PanicUnknown tests arm that exact holding path
without calling `posix_spawn`; they are not evidence of an actual Reader launch.

Domain refunds do not change. Host path/frames can still outlive physical reap,
and the transferred range endpoint can outlive the Reader. Their complete future
invoice must retain original runner/control or settlement backing through actual
last use/join/release. This slice does not solve that still-Missing full phase
census or keep late values on the four-Reader count.

## Executed scopes and their limits

All following fixtures use a finite private original test
account; it is not a production qualification or original Core Authority.

- Three pure platform tests validate integer/socklen widths, separate returned
  length/value rules and the fixed option allowlist, without syscalls.
- Five lanes groups run each in an isolated unit-test child process. They use
  real owned local pairs/duplicates and actual fixed option-setting calls with
  scripted observation/error points. They cover every setup step, every initial
  and final observation, panic/cancel, absent/insufficient original money,
  deadline, exact nonblocking choices, each dup/action/attribute failure, and
  typed no-pid uncertainty. FD closure is observed before local retirement and
  other local test owners must retire first. No test case calls native spawn,
  signals or waits on a fabricated pid, or imports a source/credential.
- Two additional Contract tests exercise missing root lockfile and content
  changes to root lock/manifest/toolchain through the same real identity helper.
  Existing identity and ownership assertions remain intact.

Two ignored scopes were each explicitly authorized and executed exactly once:

1. `hdfs_reader_startup::lanes::platform::tests::native_darwin27_capacity_abi_and_defaults_without_sockets`
   reads only cohort/default values and their native lengths. It creates no socket.
2. `hdfs_reader_startup::lanes::tests::native_darwin27_all_six_end_readback_under_original_fixture_payment`
   exercises actual selected six-end creation/settings/readback and cleanup under
   the finite fixture hold. It starts no Reader and grants no production price.

Scope C ran on the original reviewed source. It reported Darwin 27.0.0,
macOS 27.0.1 and arm64, with `c_int_bytes=4`, `socklen_t_bytes=4`,
`sendspace=8192/sendspace_length=4` and `recvspace=8192/recvspace_length=4`.
No socket was created by that test. It was not repeated after the mechanical
lint correction; all platform source bytes remained unchanged.

Scope D ran once on the final source through the actual production Darwin
helper. Every endpoint passed both initial and final equality/length checks:

| Unique endpoint | Initial send / recv | Initial returned lengths | Configured send / recv | Configured returned lengths |
| --- | --- | --- | --- | --- |
| Control parent | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |
| Control child | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |
| Private parent | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |
| Private child | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |
| Range parent | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |
| Range child | 8192 / 8192 | 4 / 4 | 65536 / 65536 | 4 / 4 |

These values are established by the successful strict predicates over actual
native replies, not an added raw per-call telemetry stream. The original test
assertions also observed every recorded FD closed (`F_GETFD` / `EBADF`) before
local retirement. The finite fixture reserved once, retained its 1 MiB hold
after lane closure while other locals remained, and returned to zero only after
those locals and the original guard retired. This is fixture payment/lifecycle
evidence, not the missing production payer or full price.

The five B child modes also completed with actual exit 0. Their executed
assertions checked the same close-before-retirement ordering, one original
reservation, and retained 1 MiB/zero local-retired/one typed-uncertainty report on
unknown outcomes. The actual-pid callback count remained zero; no fake Reader pid
was signaled or waited. Raw child replay logs and assertion evidence are retained
separately; replays are not additional independent feature gates.

### Source binding, reviews and verification

The initial reviewed 13-file manifest was
`prisena-hd13-paidlanes-candidate-20261103.json`, SHA-256
`9a2edb8b036a1819b9e6ff6cc372b3f95e3b7963113044cd302abc6ab1e1aea3`.
Standards and Spec reviews each reported zero P1/P2. Initial library checks,
scope A/B/C and affected regressions passed. The first strict check exited 101
only for an unused production `enumerate()` index; it was not a test failure.
That original log and exact original source remain preserved.

The mechanical correction removes that unused production index and maps the
test-only fixed targets 204/205/206 to the same Action 3/5/7 and close 4/6/8
injections. Assertions, operation/checkpoint order, original payments and
capacity/ABI rules did not change. Both original reviewers independently
verified the exact narrow delta and reported zero new P1/P2. The affected B
groups and three-package strict gate then passed on the final source.

The final 13-file manifest is
`prisena-hd13-paidlanes-lintfix-candidate-20261103.json`, SHA-256
`5b491115b518501a47aec9dee7a5c10ba45f333328871d2736b7c8024582a613`.
Only Host's startup facade changed from the first candidate; its final SHA-256 is
`31063f66238b805fd514864862c76a7b32710e66850618bae5f1162012b41040`.
The unchanged platform source SHA-256 is
`b928980f659d54a7f58bcbba1c8d6246779d08799f061f6fcbe3c57d9a6e5451`.
All nine final Rust file hashes/modes were rechecked before this documentation
update. No assertion was weakened or changed.

The complete execution record is
`prisena-hd13-paidlanes-verification-20261103.json`, SHA-256
`e607ba6ef0dec6cf9c3187540ee3378547e2a9f1b95dd7405be6923a792984e5`.
It binds each command to its original or final source, records the first lint
failure, all final exits/log hashes, raw child results, the once-only C/D scopes
and the final D unit executable hash. It is not paired application/Reader C2
artifact evidence.

| Scoped gate | Result |
| --- | --- |
| Host, Core and Contract library check, locked | Passed |
| Pure platform checks | 3 passed |
| Shared source identity checks | 5 passed |
| Isolated local FD failure groups | 5 passed; repeated after lint correction |
| Prior Core qualification/runner/account/source/runtime and Host ownership | 26 passed |
| Explicit once-only C and D API probes | 1 + 1 passed |
| Final three-package all-target Clippy, warnings denied | Passed |
| Host/schema normal+build dependency graphs, both macOS targets | Engine-free |
| Workspace format, HDFS source inventories/exact patches, diff check | Passed |

There were 39 distinct regular selected tests plus two explicitly authorized
API probes, all passing. The shared target used two jobs and no incremental
compilation; the 15 GiB stop boundary was not reached. Both scoped leases were
released after compiler exit, with no new target or cache deletion.

These API probes are separate from scripted failure injection and none
substitutes for production original funding, complete price, positive
qualification, a kernel/RSS bound or paired Reader C2. Required full feature
matrices, fresh paired artifacts and native C1/C2 remain separate. The actual
Source Job payer and concrete Authority/Supply/Delivery/bridge remain Missing.

## Source closure

The existing watched Host subtree includes the new modules; lanes and platform
are additionally required files. Root `Cargo.lock`, `Cargo.toml` and
`rust-toolchain.toml` contents join the same source identity to bind the selected
dependency graph and pin declarations. Their actual files are unchanged. This
adds no dependency edge, protocol, descriptor or WebView DTO and does not attest
an executing compiler or kernel. Rebuild paired artifacts after identity changes.
