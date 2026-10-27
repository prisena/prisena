# Public profile seam: observed checks

Date: 2026-10-27. These are standalone synthetic-data checks, not native
application, cryptographic, GSS, KDC, HDFS or credential qualification.

The seam was assigned before tests: exported `hdfs_profile_create` followed by
official MIT profile/string/context consumers and releases. No internal
callback mocks, allocation counters or private symbols are used.

## Observed vertical red/green sequence

1. Wrote the constructor + official `profile_get_values`/`profile_get_string`
   consumer test with a constructor stub returning `ENOSYS`. Running `check.sh`
   against the existing 1.22.2 install exited 1 at:
   `hdfs_profile_create(relations, 1, &profile) == 0`.
   Implemented owned copied data and the four official callbacks. The same
   command exited 0 with `PASS public consumers read the frozen relations`.
2. Added the duplicate complete-path refusal case. It exited 1 at:
   `hdfs_profile_create(relations, 2, &profile) == EEXIST`.
   Added duplicate-path detection; both cases then passed.
3. Added duplicate-value refusal within a relation. It exited 1 at:
   `hdfs_profile_create(&relation, 1, &profile) == EEXIST`.
   Added duplicate-value detection; all three cases then passed.

Subsequent public-seam coverage was green on its first run because the initial
copied, bounded representation already supported it. No implementation was
damaged to manufacture extra red results. The cases verify ordered multiple
values and empty values; mutated/freed original arrays and non-NUL-terminated
byte spans; mutable caller results surviving profile release; profile/context
copies surviving their original owner; four concurrent readers of two distinct
profiles (200 reads per reader); malformed/NUL/oversized/SIZE_MAX inputs and
empty failure outputs; exactly 65536 copied bytes accepted with the next byte
refused; maximum count/depth/name sizes accepted; missing relations, explicit
string defaults and unsupported mutation. All 11 cases pass.

An initial direct `profile_copy` test failed to link with
`Undefined symbols for architecture arm64: "_profile_copy"`. Source export
lists and `nm -gU` confirmed that declaration is not exported. The retained test
uses the official exported `krb5_init_context_profile` → `krb5_get_profile`
chain, releases the original profile/context, then consumes the surviving copy.
The adapter never depended on the missing symbol.

## Observed build/runtime cohort

Compiler: Apple clang 21.0.0 (`clang-2100.3.34.2`), arm64 macOS.

Both pre-existing installs report `Kerberos 5 release 1.22.2`:

- `/private/tmp/prisena-mit-clean-v3-build-20261027/install`
- `/private/tmp/prisena-mit-service-ticket-build-20261026.5_40ywj3/install`

The first is a **fresh build of the historical v3 patched source**, not an
unpatched pristine installation. Its existing `build-record.json` records
official archive SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`
and historical patch SHA-256
`5e0ea575d117072ac24831492b6b00f21e561a66cc2de36c53806e782c0d6ed2`.
This slice inspected pristine official profile sources, uses only its exported
profile/context seam, and did not alter, rebuild or adopt either install.
These observations do not qualify an unpatched binary cohort.

From the repository root, the final commands are:

```bash
bash spikes/hdfs-credential-kernel/profile/check.sh \
  /private/tmp/prisena-mit-clean-v3-build-20261027/install \
  /private/tmp/prisena-profile-check-red1
bash spikes/hdfs-credential-kernel/profile/check.sh \
  /private/tmp/prisena-mit-clean-v3-build-20261027/install \
  /private/tmp/prisena-profile-check-asan --asan
bash spikes/hdfs-credential-kernel/profile/check.sh \
  /private/tmp/prisena-mit-service-ticket-build-20261026.5_40ywj3/install \
  /private/tmp/prisena-profile-check-controlled
```

Each caller-created output directory is under `/private/tmp`; only the test
binary is written there. All final commands exit 0 with 11 PASS lines. The
ASan/UBSan run reports no diagnostics for adapter/test code. Its linked MIT
dylibs are prebuilt and uninstrumented. `otool -L` confirmed the sanitizer test
binary links the explicit `clean-v3` prefix's `libkrb5`, `libk5crypto` and
`libcom_err`, rather than system Kerberos.

There is no injected allocation-failure test and no claim about exhaustive
upstream OOM propagation, a leak-free whole-process MIT/GSS lifecycle or
erasure. No real credential, profile file, environment/default-profile fixture,
service, application bridge, Cargo dependency or historical proof was changed.
