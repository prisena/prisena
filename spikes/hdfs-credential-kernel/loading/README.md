# MIT loading and explicit-profile cohort

2026-10-27, excluded from the Cargo workspace and application. This narrow slice
reconstructs the exact merged [offline scoped owner](../scoped-gss/README.md),
then removes its macOS CCAPI/Apple Kerberos framework selection. It runs only a
small public immutable-profile/context constructor smoke and native image/symbol
metadata inspection. **The newly built GSS functional cohort remains unqualified.**
No credential cache operation, authentication, GSS initiation or SASL exchange is
part of this harness.

## Exact source policy

Official MIT 1.22.2 commit
[`8570e77819563e036027e1da789d08ec9333ed4d`](https://github.com/krb5/krb5/tree/8570e77819563e036027e1da789d08ec9333ed4d),
archive SHA-256
`3243ffbc8ea4d4ac22ddc7dd2a1dc54c57874c40648b60ff97009763554eaf13`.
The unchanged, complete [upstream inventory](../scoped-gss/upstream-inventory.json),
original [NOTICE](../scoped-gss/upstream-NOTICE), original
[README](../scoped-gss/upstream-README), exact
[predecessor patch](../scoped-gss/scoped-source.patch) and original per-file notices
remain authoritative. No upstream file is deleted. No root dependency, manifest,
lockfile or application build changes.

[predecessor.json](predecessor.json) pins the merged predecessor's source inputs,
source/mode manifest, immutable-profile files and verification record. Preparation
checks these identities against that record and runs the predecessor's complete
source/mode and exact-patch verifier before applying this slice. The
[two-file incremental patch](loading-source.patch) and
[before/after hashes and modes](source-changes.json) change only `src/configure.ac`
and the archive's generated `src/configure`. The original 4,865 entries plus the
predecessor's four added files remain present: 4,869 entries.

The upstream Darwin branch sets `macos_defccname=API:`, defines
`USE_CCAPI_MACOS` and links `-framework Kerberos`; the native API cache backend
imports `cc_initialize` and uses CCAPI function tables. The controlled branch
keeps KCM build support, sets a non-credential-bearing MEMORY default name, omits
CCAPI's macro and framework flag, and configures with `--with-krb5-config=no`.
Changing `DEFCCNAME` alone does not remove that upstream backend or dependency.
See the exact [configure source](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/configure.ac#L1416),
[link rule](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/Makefile.in#L44)
and [backend](https://github.com/krb5/krb5/blob/8570e77819563e036027e1da789d08ec9333ed4d/src/lib/krb5/ccache/cc_api_macos.c#L34).

The archive's generated script identifies Autoconf 2.71; the installed generator
is 2.72. This patch preserves the archive-generated script and applies the same
literal shell-block change to it and `configure.ac`; it does not claim a fresh
Autoconf regeneration. Both exact files are inventoried. A later regeneration
requires its own tool/source review.

## Public seam and reproduction

[smoke_profile_context.c](smoke_profile_context.c) supplies a fictional explicit
realm and the policy's AES256-SHA2 name through the unchanged immutable-profile
constructor. It checks copied input/read-only behavior, creates and copies secure
MIT contexts, releases originals, observes independent retained profiles, and
releases them. It never requests credentials, opens a cache or calls a GSS API.
The profile adapter is compiled into the smoke from the same pinned source as
the private adapter in the built GSS library; that private GSS path is not
exercised.

`dladdr`/`dlsym` and dyld's image enumeration identify the actual loaded public
MIT symbols and five built MIT dylibs. The Python harness checks their paths and
hashes and rejects native Kerberos/GSS/Heimdal frameworks and direct native
`cc_initialize` imports. These are finite loading/ABI observations, not a complete
internal call-graph or syscall-denial proof.

From the repository root, supply the already obtained exact archive and a fresh
private output directory:

```sh
python3 spikes/hdfs-credential-kernel/loading/build_and_check.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-loading-normal
python3 spikes/hdfs-credential-kernel/loading/verify_source.py \
  /private/tmp/krb5-1.22.2.tar.gz /private/tmp/prisena-loading-normal/source
```

No script downloads dependencies. Build commands and the smoke receive an explicit
child environment without inherited loader/authentication/proxy/configuration
variables; no global environment or user default profile/cache file changes.
Preparation and verification are source-only. The build does not run upstream
`make check`, earlier scoped-GSS tests or any SASL fixture. Outputs, complete
installed-package inventory, raw logs and runtime image metadata remain in the
new private prefix; [verification.json](verification.json) binds the observed run.
[TESTING.md](TESTING.md) distinguishes red, actual execution and unrun work.

## Still unqualified

Removing this particular framework dependency does not establish a closed MIT
runtime. KCM/Mach, other cache backends, generic exported APIs, locator/network
routes, mechanism/plugins, internal allocation/funding, cleanup/erasure and the
full call graph remain open. MEMORY build defaults do not enforce default-identity
refusal. Existing owner guards remain source policy, not a new runtime no-KDC
proof. This slice adds no credentials or cryptographic-role acceptance.

The installed MIT package contains broader upstream tools, libraries, plugins and
exports than a future application delivery needs. Current install names/rpaths
use the private absolute build prefix; the artifacts are not a relocatable signed
application bundle. Actual selected native dependencies, runtime search paths,
exports, signing/library validation and Host/Reader roles still require coherent
qualification. No sanitizer run, authentication, GSS/SASL functional replay,
HDFS read, ordinary-client coexistence, source/Job accounting or native
application acceptance follows from this loading smoke. The interrupted
validation remains stopped and is not replaced or reported as completed here.

Tracked follow-ups remain [scoped GSS cleanup](https://github.com/prisena/prisena/issues/804),
[Reader confinement](https://github.com/prisena/prisena/issues/813) and
[Host acquisition](https://github.com/prisena/prisena/issues/814).
