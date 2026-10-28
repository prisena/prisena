# Application auth and paid file observation: normal HDFS source cohort

This compact package reconstructs the exact source used by one successful normal
pure Rust HDFS authentication and file-read run. The source commit is
`e55cfaa8fe05fe2dae87b7b578e75a133314431a`; the frozen source index is
`eb79e5ba4ad496b4204f00edbc87e541cba76731b629fedd18c78cd1dfff410c`.
There are 227 inputs plus the index: 202 exact files are already in the
application repository and 25 distinct inputs live under `inputs/unmapped/`.
The controlled provider inventory and existing production crates are referenced,
not duplicated as a second source tree here.

`assemble.py` is a source-only copier. It checks every declared input's SHA256,
length and mode, refuses symlinks/undeclared inputs, creates a fresh private
temporary directory and verifies the complete reconstructed tree and unchanged
originals. It invokes no compiler, container, authentication or client. The actual
publication reconstruction is recorded in `assembly-verification.json` and the
source freeze in `source-freeze.json`. Original provider tests/data are only
opaque copied/hash-checked inventory bytes; do not inspect them semantically or
execute them through this cohort.

## Completed normal run

The byte-preserved public receipts under `evidence/` bind the actual offline
Linux build and normal run to these selected application source bytes. Their
hashes are in [the public receipt index](evidence/index.json). Both compiler and
normal containers returned actual/cleanup Docker wait 0 and were removed. All
20 actual child waits returned 0, with no forced child termination or cleanup
failure; the private state/configuration/code directories were removed.

The client uses the actual `prisena-hdfs-auth` public
`confirm_keytab → prepare → begin → run` surface, acquiring exact type-20 NN/DN
services through externally owned Rust Host IO. The actual four KDC exchanges
transferred 4,996 bytes. The client binary is static AArch64 Linux with no
interpreter, dynamic segment or needed library. Infrastructure Hadoop/Java and
kinit only prepare and seed the owned disposable services; the client and its
authentication are Rust.

Each of the two observations uses one native protected
`getLocatedFileInfo(needBlockToken=true)` RPC. The actual file-observation leaf
admitted 6,424 logical bytes in total and copied into the actual prepaid mapping
storage. DN requests borrow its token/replica/content views, with the explicit
configured stock-to-GSS endpoint mapping. The before/after comparison uses the
complete content witness: file ID, length, mtime and the full ordered
pool/block/generation/offset/length vector. Tokens and locations remain separate
private access data.

The normal oracle passed for a 346,300-byte Parquet file with six ordinary blocks,
five ranges totaling 1,133 requested bytes, 13 DN reads and 13 actual EOFs.
The client verified 105 packets, 350,584 physical data bytes and 686 CRC32C chunks;
actual NN/DN privacy-record counts were 2/195. Full-file comparison is a finite
test oracle and adds no application staging. Requested context flags are not
peer-flags evidence.

The unchanged selected local reservation ceiling was 16,777,216 bytes, the actual
peak was 10,782,403 bytes and the live debit was zero after actual owner Drop.
These are original selected-payment counters, not process heap/RSS or a native
application aggregate-account proof. The provider's separate reviewed Working
correction remains its own source-bound proof.

The normal lock has 79 packages. All 72 registry identities/checksums occur in
the application lock. For both macOS and Linux targets, the selected provider
package/feature subtree matches the application's selected auth/file-observation/
mapped-storage leaves. This is not the full native application feature or build
identity. Native keytab/vault acceptance, Host/Reader confinement, macOS HDFS,
directory browsing and application Parquet Open/Preview/SQL remain separate
unfinished gates; this cohort does not enable them.

## Reconstruct the frozen bytes

Use a checkout containing the exact root manifest/lock, selected production
crates, controlled provider and helper files named in the frozen bindings. From
a repository containing this package, supply canonical absolute paths:

```sh
python3 -I -B spikes/hdfs-pure-rust-client/app-auth-file-normal/assemble.py \
  --repository /absolute/path/to/prisena \
  --output /private/tmp/prisena-app-file-source-normal-a
```

On Linux use canonical `/tmp` instead of `/private/tmp`. The output must be a new
direct child of that temporary directory with prefix `prisena-app-file-source-`.
An existing output is refused; a partial failed output is never silently reused
or deleted. No repository file is modified.

A publication commit adds this package and its receipts outside the 202 source
bindings. It does not change the frozen index or substitute the new HEAD for
`e55cfaa8fe05fe2dae87b7b578e75a133314431a`. If those 202 selected files still
match, the publication checkout can be used directly. If a later checkout changes
one, invoke the published assembler against a separate checkout of that exact
source commit as `--repository`; the package may be read from the publication
checkout. The assembler itself need not exist in the older source checkout.
Do not regenerate the index or change source bytes to fit a later HEAD. A new
source/manifest/lock selection requires a new reviewed cohort and new evidence.

## Owned rebuild and normal run

Only after reviewing the reconstructed controls, the owner may invoke them with
Python `-I -B` and explicit already owned cache/Docker paths. The builder requires
`--application-root`, fresh `--output`, `--cargo-home`, `--docker-config`,
`--docker-cli`, `--docker-socket` and optionally `--target-cache`. It builds only
`prisena-hdfs-app-auth-file-normal-client`, locked/offline for
`aarch64-unknown-linux-gnu` with Rust 1.98.1, static CRT, one job and incremental
compilation disabled. It refuses the pre-build disk floor below 20 GiB. It
executes no client and checks all frozen source/application bindings before/after.

The matching runner requires `--repository`, a fresh
`--case /private/tmp/prisena-app-auth-hdfs-case-file-normal-a`, `--binary`,
`--build-receipt`, `--module-build`, `--server-build` and the three explicit Docker
arguments above. Its unchanged strict case prefix is
`prisena-app-auth-hdfs-case-`; do not relax it. It requires this cohort's exact
source/build receipt, fixed owned Hadoop 3.5.0 one-NN/one-DN server artifacts,
no external network and no published ports. Bounded fixed public JSON receipts
and compiler diagnostics may be inspected; raw service/authentication/reader
logs remain private. No abnormal/fault/replay/tamper/stress/sanitizer or stopped
workload is admitted by the successful normal run.
