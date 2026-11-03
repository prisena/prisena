# Core ownership of closed native Reader qualification

This CP1 checkpoint follows `86f72d3252eaa5df83a6a59f6e9a5c50575b1dfb`.
It moves the still-unconstructible native qualification to Core beside its
original payer. It does not implement a concrete Reader Authority, Source/Open
admission, authentication, private supply, Delivery, platform capacity policy
or successful qualification. The source-bound checks below passed on 2026-11-03;
no native application, HDFS fixture, credential vault or Reader was exercised.

The preceding [closed-runner checkpoint](hdfs-closed-blocking-runner-20261103.md)
retains its own exact source, red/green and 25-test evidence. Its test assertions
and runtime behavior are preserved here and its 25 tests were rerun for this
source. The [Reader](../HDFS_READER.md) and
[accounting](../HDFS_ACCOUNTING.md) guides continue to own their role and original
payment requirements.

## Interface and ownership

Core's internal `hdfs_reader_startup` module owns the only possible future native
`SelectedNativeStartupQualification` construction. Its fields remain private;
there is no constructor, decoder, Default, numeric importer or test success
factory. The original reading ledger now refers to this Core type through its
internal startup entry. That mechanical move changes no claim, ceiling, domain
retirement rule or already-issued payment.

Host keeps `SelectedReaderStartupCensus::for_authority<A>()` as readonly actual
generic measurements and retains the existing physical lifecycle traits and
close/reap/ConfinedReader facts. Host no longer exports native qualification.
No Host dependency on Core, Worker runtime, DataNode or mapped storage is added.
There is no cross-crate handoff of trusted byte counts, type-name echoes or
arbitrary closures to manufacture qualification.

`inspect_selected()` and `CensusReport::require_complete()` are the same internal
interface the future native admission must cross. The report uses fixed arrays,
has no Drop/heap backing and declares a compile-time 512-byte ceiling. Inspection
is a `const fn` over actual `Layout::new::<T>()` measurements. The test invokes
that same interface in a constant context, so inspection has no runtime socket,
thread, process or credential entrance. There is no accepted flag, total price,
component mutation or partial-success conversion. `require_complete` currently
returns only `Unavailable` with the explicit missing set.

The new internal module and the uncallable native reservation entry have focused
dead-code allowances because no admitted production caller exists. The types
are not made public merely to satisfy unused-code lint. No old runtime/ownership
checks are suppressed by these allowances.

## Known storage is not a complete phase quote

The fixed report measures nine actual existing inline types: Host startup
frames, child pre-Grant frames, the distinct child Profile-verification scratch,
native process/runner/value payment wrappers, and actual runner control,
registry and thread-affine context storage. Runner measurements come from a
private const accessor over the same types used by the actual runner, not a
handwritten mirror or generic caller closure.

An inline Layout is explicitly not that owner's complete backing or a subsystem
price. In particular the report does not call `selected_runner_bytes()` and does
not measure the current `Unavailable` bridge body as a future execution quote.
It does not instantiate `for_authority<TestProbe>` or a production-shaped stub.

The following remain Missing: native Authority, original Source/Job composition,
Auth preparation, private Supply, range Delivery, the real Reader execution
bridge, complete simultaneously-live Host/child phases, and selected platform
capacity policy. Existing service/capsule/source/escrow leaf owners do not fill
their missing concrete composition. A future complete profile must account for
their actual backing and overlap, including Host service keys/capsule while the
Reader imports private material, and independent late-value/Source retirement.

## Source identity closure

The Contract build identity retains its existing source domain tag and sorted
relative-path/content hashing. Its shared build-time helper now includes the
actual Core connection wrapper, ControlArc definitions, runner and closed
runtime, original account/reading/native startup payer, retained/source/capsule
owners and this new profile module. Core/Host root module declarations and
manifests are included so changing their source selection cannot leave the
same identity. Required files must exist; watched source
directories also admit newly added implementation files to the hash. The helper
itself is part of the selected source closure.

The helper reads selected source files; it does not compile Core or introduce a
Cargo dependency back to Core. Host/child source closure and descriptor checks
remain intact, and no protocol, descriptor or generated wire field changes.
`BUILD_ID` still detects the selected source composition, not a binary/library
attestation or platform-policy proof. Exact toolchain/platform/feature cohorts
and paired artifact qualification remain separate obligations.

## Source-bound verification and pending gates

The Core regression crosses actual selected inspection and completeness refusal
using a real original reading account. It expects the current missing native
implementations and verifies unchanged original/aggregate live, peak, spending,
assignment and fault state. It creates no successful qualification or Source
grant; inspection is evaluated at compile time. Existing 25 runner/account/Host
tests retain their assertions; only a renamed-type comment follows the move.

Contract helper unit tests use owned temporary source mirrors to exercise a
missing required Core profile file, content changes under unchanged path/type
names, and newly added source files. They use the same selection/hash helper as
the actual build, without changing the checked-in source or inventing a profile.
All four new tests passed, followed by the preserved 25 tests. No Rust or test
assertion correction was needed during compilation, execution or strict checks.
Independent Standards and Spec reviewers each reported zero P1/P2 on the exact
17-file candidate and rechecked every file hash/mode. Standards also reported no
determinate documented violation or actionable baseline smell.

The reviewed candidate manifest is
`prisena-hd13-cp1-candidate-20261103.json`, SHA-256
`3e22125d755d43ffb06444b072c4676a8dab8dda1a522c3549ed69a7a2826e0a`;
the independent review record is
`prisena-hd13-cp1-static-review-20261103.json`, SHA-256
`fe01a56e77ef25f768122cda55ad7ceba2fb8fda53f28fdace6c3d4eae19f8be`.
All 13 Rust files retain those exact bytes and modes. Only documentation was
updated after the checks to record the actual outcome.

The verification manifest is `prisena-hd13-cp1-verification-20261103.json`,
SHA-256 `545677057b4af62d93e4ba402714c83bcc570d8d7ad1dcf746ac21475272ad2d`.
It records source hashes, actual commands, exits, log hashes and executed unit
artifact paths. These are scoped library/unit results, not paired application
artifact or native acceptance.

| Gate | Result |
| --- | --- |
| Core, Host and Contract library check, locked | Passed |
| Actual selected Missing/original-account refusal | 1 passed, 0 failed |
| Shared source-identity helper regressions | 3 passed, 0 failed |
| Preserved runner/account/source/runtime/Host regressions | 25 passed, 0 failed |
| Core, Host and Contract all-target Clippy, warnings denied, locked | Passed |
| Host/schema normal+build graphs, aarch64 and x86_64 macOS | Both targets engine-free |
| Workspace format, HDFS source inventories/exact patches, diff check | Passed |

The 25 preserved cases comprise 8 runner, 6 native-startup account, 7 retained
Source, 2 existing-runtime and 2 Host-guard tests. The graph gate checked Core,
Tauri without default features, Tauri with `custom-protocol`, and schema export
on both targets. Checks used the existing shared target, two build jobs and no
incremental compilation. Minimum observed free space was 17.014 GiB, above the
15 GiB stop boundary; no target was created or cache removed.

The required full feature matrix, fresh paired Host/Worker artifacts after this
BUILD_ID change and native C1/C2 remain pending. These scoped checks do not
replace those gates or activate a Reader/source caller.

The next implementation still needs concrete actual Authority/Supply/Delivery
owners and the complete phase census. Paid lanes must later prepay selected
initial/configured capacity before creating pairs, validate all six endpoints,
and preserve actual close/dup/spawn/reap ownership. Missing work continues to
refuse. No default payer, new Root ledger, late allowance increase, extra AS,
cross-operation TGT, SDK/protocol route or later-Job G/H entrance is introduced.
