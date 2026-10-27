# Loading-slice verification

2026-10-27. The agreed public seam is the unchanged immutable-profile constructor
plus official MIT profile/context create-copy-release APIs, and actual native
image/symbol metadata. This is a loading-only slice. No test calls credentials,
authentication, GSS initiation, SASL, a KDC or HDFS.

## Actual red

The metadata checker ran against the retained predecessor normal build at
`/private/tmp/prisena-scoped-final-normal-20261027/install` before applying the
configure policy. It exited 2 because actual libkrb5 retains its mandatory Apple
Kerberos framework dependency and direct `cc_initialize` import. This is the
preexisting artifact, not a manufactured runtime failure. The corrected exact
symbol-name result is retained in
`/private/tmp/prisena-hdfs-loading-red-corrected-20261027.json`.

The first checker draft also matched the suffix of MIT's `krb5_cc_initialize`
and incorrectly listed libgssapi. That matcher was corrected to require the exact
native symbol name before the accepted baseline red. Its initial metadata record
is retained separately at `/private/tmp/prisena-hdfs-loading-red-20261027.json`;
no claim relies on the false-positive libgssapi finding.

## Actual source checks

The pinned predecessor inputs agree with its merged verification record.
Reconstructing the full official archive and exact predecessor patch, then the
incremental configure policy, matched all 4,869 source entries and modes, with
4,865 original archive entries and only two incremental configuration files. The
incremental patch bytes and before/after identities agree. No source or license
entry was removed.

## Smoke assertion correction

The first fresh build at `/private/tmp/prisena-hdfs-loading-normal-20261027-a`
completed source verification, library build and static metadata checks, then
its smoke stopped on my incorrect expected read-only return code `EROFS`.
The official vtable API returns `PROF_UNSUPPORTED` when an update callback is
absent (`src/util/profile/prof_set.c:85–87`); the existing immutable-profile
public tests already require that value. Only the smoke assertion was corrected.
That failed run and binary remain in its private prefix. The final harness runs
from another fresh prefix; no MIT/library/profile implementation was changed to
make the assertion pass. This error is not counted as a source-policy red.

## Actual build and smoke

The exact result and executed commands are recorded in
[verification.json](verification.json). A fresh normal-only build uses a new
private prefix. Upstream builds retain upstream warning policy; the smoke and
unchanged adapter compile with C11, `-Wall -Wextra -Werror -pedantic`.

The public smoke checks three groups: immutable explicit profile behavior;
context/profile copies surviving original release and final release; actual
public-symbol bindings and dyld image metadata. It compiles the profile adapter
separately from the same pinned source; it does not exercise the GSS library's
private adapter or owned GSS APIs. Raw output lists the loaded image paths and
four public MIT symbol bindings. The harness requires the five exact newly built
MIT dylibs and records their SHA-256 hashes.

No sanitizer, leak check, allocator-failure injection, credential cache operation,
authentication, GSS/SASL exchange or HDFS/native-app workflow ran. No older test
result is transferred to this new artifact cohort. Closed KCM/Mach/cache/plugin/
export/locator routes, production package/search/signing policy, source funding,
Reader confinement and full functional/security qualification remain open.
