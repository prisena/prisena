# Immutable MIT profile adapter

This standalone, non-cryptographic kernel slice freezes bounded caller-supplied
**non-secret** relation paths and values behind MIT Kerberos 1.22.2's official
`profile_init_vtable` interface. It is outside the application Cargo workspace.
It does not select product configuration keys, algorithms, realm policy, GSS
mechanisms, plugins, credential sources or network destinations. Its tests use
synthetic realm strings and never acquire credentials or contact a KDC/HDFS.

## Interface and ownership

`hdfs_profile_create(relations, relation_count, out)` is the only adapter
operation. Each relation supplies a path of explicit byte spans and an ordered
list of value spans. The last path element is the relation name; preceding
elements identify sections. Names and values are literal bytes: this is not a
text profile parser, and strings resembling `include` or `module` do not cause
configuration loading here.

The caller supplies valid readable arrays for their stated finite counts and
readable storage for each span's stated length, stable for the constructor's
duration. A trailing NUL is unnecessary. Input arrays/storage and `out` must
not overlap. The adapter cannot validate arbitrary C addresses. No secret may
be passed through this interface; that policy is a caller obligation.

On success, all relation data has been copied. The caller may immediately
mutate or free every input array and byte span. The returned official
`profile_t` belongs to the caller and is released with `profile_release`.
Official `krb5_init_context_profile` and `krb5_get_profile` copies own independent
snapshots, so they survive release of the source profile/context. The module
has no global selected profile or shared mutable data.

Read the handle with official `profile_get_values` and `profile_get_string`.
MIT copies returned data; release it using `profile_free_list` and
`profile_release_string`. Results can be mutated by the caller and can outlive
the profile. Multiple readers may query the same live profile concurrently;
release must be excluded while that handle is in use. Independent profiles
may be constructed, queried and released concurrently. MIT contexts retain
their own official thread-use requirements.

This is a read-only, non-iterable profile. Mutation/iteration operations are
unsupported. Missing paths return `PROF_NO_RELATION`; official string lookup
retains its explicit caller-default behavior. An empty relation set is valid.
This module does not ensure that a consumer has supplied every policy key or
prevent that consumer from using its own defaults or other configuration
sources. Constructor code itself performs no file, environment, default-path,
plugin or network reads.

## Finite admission

| Input | Limit |
| --- | --- |
| Relations | 0–64 |
| Path depth per relation | 2–8 |
| Bytes per name | 1–255 |
| Values per relation | 1–16 |
| Bytes per value | 0–4096 |
| Total copied name/value bytes, including one added NUL per span | 65536 |

All non-empty input arrays and all span data pointers must be non-NULL,
including an empty value's data pointer. Embedded NULs are rejected. Duplicate
complete relation paths and duplicate byte-identical values within one
relation are rejected; repeated names in different paths are ordinary data.
Values keep caller order. Inputs are bounded before byte scans; construction
never calls `strlen` on caller input.

When `out` is non-NULL, every failure sets `*out = NULL` and retains no
constructor-owned snapshot. A NULL `out`, malformed counts/pointers, empty
names or embedded NULs return `EINVAL`; an exceeded finite cap returns
`E2BIG`; duplicates return `EEXIST`; allocation failure returns `ENOMEM`.
An official initializer error propagates. Error precedence for an input
violating several conditions is not specified. Caller ownership of input
storage is unchanged on success and failure.

Each profile owns one fixed-size snapshot: a 64-entry table of finite path/
value offsets plus a 65536-byte buffer. Copying duplicates that allocation;
there is no reference count or retired backing file. Each lookup allocates at
most 17 pointers for its callback result, borrowed from that live snapshot,
and frees the vector after MIT copies its strings. Bounds apply to this
module's data, not total MIT/context allocation, the number of aliases the
caller creates, process memory, or a Job resource account.

## Build and public-consumer checks

Supply an explicit trusted MIT 1.22.2 install and an existing output directory
under `/private/tmp`. Nothing is downloaded or built into the checkout.

```bash
profile_out=$(mktemp -d /private/tmp/prisena-profile-check.XXXXXX)
bash spikes/hdfs-credential-kernel/profile/check.sh \
  /absolute/path/to/mit-1.22.2/install "$profile_out"
bash spikes/hdfs-credential-kernel/profile/check.sh \
  /absolute/path/to/mit-1.22.2/install "$profile_out" --asan
```

The script checks the reported version and compiles with `cc -std=c11 -Wall
-Wextra -Werror -pedantic -pthread`. `--asan` enables AddressSanitizer and
UndefinedBehaviorSanitizer for this adapter and its tests; an already built
MIT library is not thereby instrumented. The version check is not a source,
patch, binary or dependency-cohort verification. The output directory is
explicit and owned by the caller; the script replaces its `test_profile`.

The test seam is the exported constructor followed by official
`profile_get_values`, `profile_get_string`, `krb5_init_context_profile`,
`krb5_get_default_realm`, `krb5_get_profile` and release functions. Tests do not
call callbacks directly, inspect private state or count allocations. See
[TESTING.md](TESTING.md) for observed red/green and qualification limits.

## Official source contract

The inspected official 1.22.2 archive has SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`,
matching official commit `8570e77819563e036027e1da789d08ec9333ed4d`.

- [Public vtable and callback ownership](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/profile.hin#L130-L270)
  and [official backend documentation](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/doc/plugindev/profile.rst#L31-L49):
  core krb5 needs lookup/free only; owned cleanup requires copy. This adapter
  implements those four callbacks and leaves iterator/write/flush callbacks NULL.
- [Initializer, vtable copy and cleanup](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_init.c):
  the vtable is copied, initial callback data stays with this constructor on
  failure, and profile copies use the copy/cleanup callbacks.
- [Official query implementation](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/util/profile/prof_get.c#L133-L213)
  copies callback strings before releasing their vector. Lookup success must
  contain at least one value. Its `profile_get_values` loop ignores individual
  `add_to_list` allocation errors; this slice does not claim exhaustive
  propagation of upstream internal allocation failures.
- [Context profile copies](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/os/init_os_ctx.c#L433-L455):
  supplied profiles and `krb5_get_profile` use the copy callback.

Although `profile_copy` is declared in the public header, it is absent from
the official library export lists and the tested macOS dylib. Tests exercise
the exported context/profile copy chain instead. No private symbol, patched
profile hook or historical process-global profile setter is called.

This implementation closes only the owned in-memory profile-data slice. It
does not close all MIT/GSS ambient reads, mech/plugin discovery, per-Job
credential domains, Host acquisition deadlines, cleanup/erasure, source
quiescence, aggregate resource accounting, native application integration or
distribution acceptance. Those claims require separate implementation and
evidence. The historical file-backed proof remains unchanged.

The [publication verification record](verification.json) binds the four compiled
source/script hashes, actual linked MIT artifacts and two fresh normal/sanitized
runs. That record is historical sanitized evidence; its observed prefix paths
are not active defaults. Each replay records a new artifact identity.
