# HDFS startup shape and bounded entry candidate

This HD-13a slice follows `d8376935`. It implements part of the source
closure required by accepted ADR-0252 (`c0c724f5`), without a positive
qualification constructor, platform price, Source/Open/Job caller, new wire
field or descriptor, Auth/SDK change, native Reader run or acceptance. The
original process/runner/late-value accounting remains unchanged.

## Actual storage and build identity

The pure native contract module `hdfs_reader_startup_shape` defines the real
`HostStartupFrames` and `ReaderPreGrantFrames` used directly by Host and child.
Their compile-time size checks bind the complete fixed frame storage to the
existing frame constants. They are storage owners, not serialized mirrors or
payment proofs. The child's outer Profile and Grant remain in that actual
owner before the imported partition exists.

`ReaderProfileVerificationScratch` is the separate profile value and frame
actually created during partition validation. Its outer counterpart remains
live, so the census counts both owners instead of treating them as one buffer.
Host and child no longer maintain unrelated arrays and a third handwritten
size subtotal for these frames. The buffers are allocation-free Rust storage;
their containing frame/Box/process still requires its original payment first.

Contract `BUILD_ID` now also reads the actual Host startup directory and facade,
Worker runtime entry facade, and DefaultWorker main/library entry sources.
The new pure contract shapes are already in the ordinary contract source
closure. This creates no Host dependency on Worker runtime, DN or mapped-storage,
and changes no private message/descriptor field. Both artifacts must be rebuilt;
the identity is still not a binary signature or a complete loading attestation.

## Reader-only bounded entry and executable

The actual DefaultWorker main checks Darwin's native argc/argv for exactly one
`--hdfs-reader` argument before `args_os().collect()`. Comparison reads at most
the fixed role plus NUL and stops on the first mismatch. The selected Reader
route retains no argument Vec or OsString. The ordinary owned-argument dispatcher
handles Format Worker arguments as before and now rejects a Reader flag instead
of providing a second owned-Vec Reader entrance. The CLI Reader flag remains
supported through the bounded main entry. No caller path or environment value
selects the Reader executable.

The existing known `__CF_USER_TEXT_ENCODING` removal remains before threads.
Reader envelope validation then borrows the CRT environment vector to require
emptiness and checks cwd using a two-byte caller buffer for exactly `/` plus NUL.
It no longer materializes an unbounded environment iterator or current_dir PathBuf
just to reject them. Its temporary `/dev/null` comparison File and stdio validation
remain, as does the bounded fcntl scan for every other inherited descriptor.

The Reader-specific Host executable owner uses two actual independent
`PATH_MAX=1024` arrays. `_NSGetExecutablePath` writes only into the admitted input
buffer; a larger requirement is unavailable rather than a growth or truncation.
The existing canonical-Host/sibling selection is preserved with caller-buffer
`libc::realpath`, using the selected `realpath$DARWIN_EXTSN` binding. The fixed
Worker sibling is also canonicalized, required to remain in that same canonical
bundle/development directory, and checked as an executable regular file before
spawn. A symlink escaping the directory is refused. No PathBuf/CString heap copy
or allocating `realpath(NULL)` branch is used. The original generic Format Worker
locator is unchanged.

This is a narrower supported local executable-path length than the old dynamic
helper: an overlong dyld/canonical/sibling path refuses. It is not a lower HDFS
namespace path limit. Native loader/realpath internal implementation costs are
not proved zero; the complete selected platform profile must still name and
fund the required allowance and record its residual limits.

The selected SDK27 sources used for this change are:

| SDK-relative source | SHA-256 | Relevant contract |
| --- | --- | --- |
| `usr/include/mach-o/dyld.h` | `063806f7bf9787ac1a9290eb3211e1c1e51571a3bc0f30cbb58a69647bd21d2b` | `_NSGetExecutablePath` returns 0 on copied output, -1 plus required size on shortage; output may need canonicalization or exceed PATH_MAX |
| `usr/include/sys/syslimits.h` | `170629c923b4ef2b7132dc8a9d71e9f010332bada56363f619b7c758e17d2c83` | PATH_MAX 1024 |
| `usr/include/_stdlib.h` | `19041cffa8a37743cc48561f75eccd96917125a7dc4d785a78049972ab1a911c` | selected Darwin realpath symbol variant |
| `usr/share/man/man3/realpath.3` | `29cf6be4e67e738f794a96af06beeac28aee650b71272272fdc33a1d58cfa97c` | independent caller buffer of at least PATH_MAX, absolute canonical output or NULL failure |
| `usr/share/man/man3/getcwd.3` | `39b78f4a938a72ed4240e5e1b939acf2fd5f0622f13a87b61f5a96a45818a1a5` | caller-buffer capacity and failure semantics |

The implementation uses the locked libc 0.2.189 Darwin realpath link-name
selection. libc marks its Rust `_NSGetExecutablePath` re-export deprecated in
favour of another crate; the SDK function is not deprecated. This slice instead
declares that exact SDK dyld.h C prototype locally, which has no Darwin alias.
It adds no dependency, changes no calling convention or bounds, and does not
guess a bare replacement for the realpath variant.

## Still required before positive qualification

The census now explicitly reports three child stdio slots and the one temporary
check FD alongside three inherited socket slots and nine Host setup slots. It
still reports partial measured ownership, not a platform price or complete quote.
AF_UNIX's six unique endpoint capacities must be independently pre-admitted and
paid, then all initial/configured values read back under the selected policy.
Duplicates need descriptor accounting without another socket-buffer allowance.
The accepted model direction is per-end, per-direction maximum of qualified
initial capacity and the selected configured bound, never an NN TCP price or
actual kernel-memory claim. No price or readback constructor is installed here.

The actual owning runner is also unclosed. The selected Rust 1.98.1 sources show
that std::thread ownership includes a Thread/notification owner, Arc<Packet>,
boxed captured closure, Box<ThreadInit>, the Darwin dispatch semaphore and
possible spawn-hook Vec/callbacks. A public JoinHandle Layout or asserted zero
hooks is insufficient. These measurable owners cannot be renamed residuals.
Their real source-backed admission and sole join, complete remaining controls,
current original Source/Job authority and original headroom checks must be
closed before `SelectedReaderStartupQualification` gains a constructor.

## Scoped verification

On November 3, locked library checks passed for Contract, Host, Worker runtime
and DefaultWorker. The new Host bounded-sibling parser and Runtime fixed-role
parser each passed one test; the existing lifecycle argument-dispatch test also
passed with the new owned-Vec Reader refusal. These tests use fixed in-memory
inputs, not the real argv/cwd/executable lookup or a Reader process.

All-targets Clippy with warnings denied passed for the same four packages.
Rustfmt, diff and the HDFS source inventory/exact-patch gate passed. Logs retain
the existing dependency warnings; unrelated inventoried providers were not edited.
The only compilation corrections were the SDK prototype declaration above and
removing explicit `drop` of the inline, destructor-free executable arrays.
Actual child-side FD closures remain explicit. The arrays remain ordinary
startup storage; removing a meaningless drop does not claim early physical
deallocation or return their original payment.

The shared target was used with two jobs and incremental compilation disabled;
source timestamps were refreshed to prevent another worktree's old interfaces
being reused. The 15 GiB disk stop boundary was not reached, no cache was cleared,
and the coordinator's preserved d78 native application was not modified.
This is a scoped source checkpoint, not all Worker gates: the required full
feature matrix, paired artifacts and native C2 workflow remain pending. No
positive qualification, complete platform price or application caller was opened.
