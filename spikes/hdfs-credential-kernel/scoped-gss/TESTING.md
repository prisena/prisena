# Offline GSS slice verification

2026-10-27, macOS Apple Silicon. Only the five operations in `scoped_gss.h`
were the agreed seam; tests use the actual controlled MIT implementation.
No private object-state mocks or fake allocation/account counters are used.

## Actual vertical red → green record

1. A public `pg_owner_create(NULL, ...)` test first failed against the ENOSYS
   stub (process exit 134). Minimal input validation then passed and left the
   output owner null.
2. A public create/close test using an actual MIT-encoded synthetic outer Ticket
   next failed against the remaining ENOSYS constructor (exit 134). Implemented
   profile/context/name/service-cache ownership then passed through the actual
   controlled native library.
3. The first public initial-step test failed in the actual library: return `EIO`,
   GSS major `851968`, minor `13`. Source inspection found that the normal MIT
   wrapper passes a zero-initialized extensions structure, while the initial
   guard incorrectly required a null pointer. The guard now requires that real
   structure to be present with no IAKERB conversation/verification state. The
   same test then returned exactly `GSS_S_CONTINUE_NEEDED`, minor zero, and a real
   AP-REQ. No peer-authentication success was manufactured.

4. A real-clock boundary test reached the supplied synthetic credential's
   exact `endtime` second and expected refusal. It failed (exit 134): the native
   first step still produced an AP-REQ because upstream compares `now > endtime`.
   A module preflight now checks `now >= endtime`, retires that channel and
   delivers no token. The same public test then passed. This checks the frozen
   local deadline against the real clock; no real issuer or live expiry proof
   is claimed.

The remaining checks were added after those slices and passed on their first
execution; they are not represented as additional red/green cycles.

## Final public-interface checks

Nine PASS groups exercise:

- Malformed constructor input leaves no owner.
- Two exact clients/services, separate immutable profile snapshots, and a
  two-service owner selecting its exact second frozen slot (with the same
  client and its corresponding service session key).
- Mixed-owner channel refusal before native use.
- Actual first AP-REQ output after original profile/key/ticket input mutation or
  free; an independent MIT decoder reads the service, and the known synthetic
  session key decrypts the native Authenticator to check client and the actual
  enctype20/32-byte initiator subkey. Repeated first-step use refuses.
- Service/channel caps, output preflight, closed IDs and reused-slot generation.
- Two owners concurrently create their own actual native authenticators.
- Partial construction, unqualified names, expired input and wrong key-length
  refusal, followed by another valid initial step on the surviving owner.
- The actual frozen end-time second refuses first use and retires that channel,
  while another owner remains usable.
- Public close deletes a partially established native context on a different
  sequential thread; double close of a null owner is harmless.

The deliberately invalid encrypted Ticket body is never authenticated or
accepted by a peer. Its session-key fixture is public test data, not an issuer
credential. Fixture decoding/encoding uses the exact MIT exported internal ASN.1
functions declared only in the test, plus ordinary krb5/GSS functions; those
fixture observations grant no additional product exports.

## Build and instrumentation scope

Normal and independent ASan/UBSan builds start from the exact archive using
`prepare_source.py`. Both compile the full controlled MIT library set, then the
public test. The adapter and test are checked with
`-std=c11 -Wall -Wextra -Werror -pedantic -pthread`; the separate adapter compile
treats unchanged MIT include directories as system headers because their inline
helpers have unused parameters under `-Wextra`. The full upstream build retains
its upstream warning settings and original toolchain/deprecation warnings; it
is not claimed to be globally warning-free.

The sanitizer build instruments the controlled MIT libraries, adapter, immutable
profile adapter and test with `-fsanitize=address,undefined` and frame pointers.
Nine groups passed with `UBSAN_OPTIONS=halt_on_error=1`. LeakSanitizer was
disabled (`ASAN_OPTIONS=detect_leaks=0`) on this macOS run. These passes do not
prove leak freedom, account zero, complete key erasure or all allocator failure
paths. No allocation or release fault-injection matrix was run. The deadline check
is before the native call; a post-call expiry publication fence is unqualified.

Actual hashes, compiler identity, linked dylibs, source-input binding and finite
results are in `verification.json`; raw build/run logs and binaries remain in
the private build prefixes named there. Source/mode and exact-patch comparison
passed for both actual source trees. No KDC, HDFS or other network service was
started; no real credential was acquired, no app was rebuilt, and no native
HDFS acceptance is claimed.

The recorded `otool` closure includes Apple's Kerberos framework through the
actual libkrb5 build. Selected offline MEMORY credentials do not qualify that
system-framework linkage, library-loading closure or ambient cache paths for
application delivery. Both builds and the parent rerun remain finite component
evidence only.

The committed unified `scoped-source.patch` intentionally retains upstream
context whitespace (blank context lines and Makefile tabs). Whole-diff
`git diff --check` flags those patch-text lines; do not rewrite the exact patch.
The ordinary source/docs check excludes only that path, while `verify_source.py`
independently requires exact patch bytes and reconstructed source identities.
