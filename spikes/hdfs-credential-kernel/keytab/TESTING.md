# Strict keytab format verification

2026-10-27. Scope: excluded borrowed byte-format parsing and a separate positive
FILE-format oracle. The primary agent selected the public parse/table/entry/
principal/key-view seam and reversible limits under the owner's standing
recommended-configuration/implementation delegation before tests. No literal
human method-name answer or new credential/adoption policy is claimed.

## Actual public red/green sequence

Logs are retained outside the repository at
`/private/tmp/prisena-keytab-{red,green}-N-20261027.txt`:

1. Header-only05 02 failed with not-implemented. The empty inventory branch
   made the test pass.
2. The independent59-byte public `u@R`/zero32-byte-key literal failed at record
   parsing. Adding bounded positive-record fields and borrowed structured views
   made it pass, including original-key pointer identity.
3. The nonzero kvno32 word plus residual zero padding was refused as padding.
   Adding first-word detection/nonzero override and residual-zero handling made
   the literal effective263 test pass.
4. A complete negative-length zero hole was refused. Checked signed inversion,
   physical extent and zero-fill skipping made its inventory/count test pass.
5. A zero marker plus zero terminal fill was refused. Terminal handling made
   the count/end test pass without inventing additional headers.

Additional boundary/refusal tests qualify implemented behavior and are not
invented extra red cycles. One test constructing a second principal changed
byte14 (name-type data) instead of byte13 (component data); its literal expected
principal exposed the test mistake. The offset was corrected; parser code did
not change. The initial failing boundary output remains in
`/private/tmp/prisena-keytab-boundaries-first-20261027.txt`. No native malformed
case or security-sequence validation was run.

## Completed Rust checks

Rust1.98.1/macOS arm64, offline/locked, disposable external target, no runtime
or build dependencies. Rustfmt and strict all-target Clippy pass.18 unit tests
exercise the public interface, with synthetic input builders used only to
construct bytes; expected structured fields/counts/kvnos/errors are independent
literal/spec examples, not computed through private parser functions.

Coverage includes empty/single/multi/duplicate/mixed-unused-algorithm inventories;
exact pointer borrowing and out-of-range entry; all10 independently worked
positive fixtures; v2-only/version truncation; every incomplete base-literal
prefix except its complete empty header; partial record lengths, positive/hole
physical extents and record-local field reads despite later bytes; INT32_MIN;
kvno32 presence/zero fallback/high-bit and low8-disagreeing override; short/larger
zero padding and nonzero hole/residual/terminal refusal; exact/+1 raw45KiB,
256 headers including terminal,64 live entries,8 components,255 UTF-8 bytes and
1024 key bytes; empty/invalid UTF-8/NUL/C0/C1 control fields; structured slash/@/
backslash/Unicode data and opaque name-type/post2038 timestamp/signed enctype
metadata; no returned partial table or input contents in errors.

Five compile-fail doctests verify table/entry input lifetimes and absent
Debug/Display implementations on secret-bearing table/entry/principal views.
They do not count a missing serde dependency as serialization evidence. Source
inspection confirms no serde/logging/allocator/unsafe code in the Rust library.
The observed layouts are table288, entry200 and principal160 bytes/alignment8;
small-layout assertions record only compiled type bounds, not dynamic stack,
heap, native allocation, original payment, erasure or account-zero evidence.

## Independent accepted-fixture oracle

The ten checked-in hex fixtures were independently worked from exact MIT1.22.2
format fields and explicit lengths; base payload53/full59 bytes. Only invented
`u@R`, metadata and public zero key bytes are present. The C expectations are
fixed separately from the Rust parser and fixture encoder. Actual cases are
base physical EOF; kvno32=263; zero-word fallback7;1/3-byte zero padding;
padding after word; zero hole; zero end marker; all-zero tail; and mixed20/18
with duplicate records. The Rust suite reads those same ten fixed fixtures.

Actual FILE oracle:10 fixture groups plus explicit-profile and image/symbol
groups,12 fixed PASS lines, stderr0. Five frozen19c5c9cc loading-library hashes,
installed headers, unchanged profile builder and original/built kt_file.c
identities were checked;12 public profile/context/FILE symbols resolved to the
expected libkrb5. Native files are task-private0700/0600 public dummy fixtures.
Child authentication/loader/config/proxy variables are not inherited. Full
compile commands, environment, input/binary/loaded-library/log hashes and retained
fixture paths and actual cleanup/absence observations are in the fresh receipt
bound by verification.json. New runner outcomes remove exact owned copies only
after helper exit/reap; no timer substitutes for reap. Earlier positive runs
initially retained their public dummy copies. Their later absence must be recorded
separately without inventing timely historical cleanup. Unknown ownership or
reap refuses unlink and records failure; exception/timeout paths and hard parent
death were not exercised or qualified by these positive runs.

Only known valid hash-pinned fixtures reach MIT. No malformed/rejected input,
real credential, user profile/cache/default keytab, MEMORY import, kinit,
authentication, KDC, GSS/SASL, service or network operation was requested. The
oracle links the existing five-library cohort but invokes no GSS function.
Success proves finite FILE-format agreement, not strict malformed-input parity,
all-path native allocation/cleanup, runtime closure, credential validity or any
Host/Reader/application capability. No sanitizer run is claimed.

## Not qualified

Native file acquisition/sheet/vault envelope/OCC, canonical/native explicit
principal and used key-role confirmation, MEMORY/TGT and bounded AS/TGS,
all copy/native allocation funding and actual final-alias cleanup, loaded
mechanism/network closure, Reader role/private delivery/final receipt and native
HDFS/Parquet/Preview/SQL acceptance remain separate. Parser lifetimes are not
budget owners. Existing loading/profile/source files, root dependencies and the
interrupted separate SASL validation remain untouched. [Host acquisition qualification](https://github.com/prisena/prisena/issues/814) remains open.

## Parent replay and late-copy cleanup

A fresh parent Rust target independently passed18 units,5 compile-fail
contracts, format and strict Clippy. A separate fresh positive-only FILE
replay passed10 fixtures plus2 setup/image groups with the same47 header/
5 library/12 symbol identities, and removed its10 owned fixture copies only
after actual child exit/reap. It supplied no malformed input to MIT.

After that replay, the parent removed exactly20 earlier retained public copies
from the two recorded task roots, checking each owned0700 directory and0600
regular single-link inode, expected size/hash and current identity before
unlink. Their current absence is recorded separately; historical timely
cleanup is not claimed. Binaries, sources and logs remain. Timeout, exception,
hard-death and other cleanup paths were not exercised by these successful runs.
