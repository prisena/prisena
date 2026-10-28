# Application authentication leaf: normal HDFS source cohort

This compact package reconstructs the exact source snapshot used by the normal
application-authentication client. The frozen source index is
`845db43cf2171e31acc811c4fde965eda7fe5378021a7fc6c6768cb728cfa717`.
It contains199 inputs plus the index:182 inputs come from exact files already in
this repository, and17 distinct inputs live under `inputs/unmapped/`. The
controlled provider and existing reader helpers are not duplicated here.

`assemble.py` is a source-only copier. It checks every declared input's SHA256,
length and mode, refuses symlinks and undeclared input paths, creates a fresh
private temporary directory, and verifies the full reconstructed tree plus the
unchanged originals. It invokes no compiler, container, authentication or client.
The recorded positive reconstruction in `assembly-verification.json` also matched
all200 files against the original frozen snapshot. Original provider tests and
testdata are only opaque copied/hash-checked bytes; they must not be inspected
semantically or executed as part of this cohort.

## Actual completed cohort

The [verification record](../../../docs/research/hdfs-auth-adapter-verification-20261028.md)
and [public receipt index](evidence/index.json) bind the successful new Linux
build and normal HDFS run to application source `e61c0c08d86abebd0a041234a77be81002e3477e`.
Twenty actual child waits and both container waits return zero; owned resources
are removed. Native application HDFS access remains a separate unfinished stage.

Reconstruction is intentionally frozen to those selected source bytes. Use that
commit's checkout when later application manifests/locks or sources have changed;
a current checkout is not silently substituted for the recorded cohort.

## Reconstruct

Use a checkout containing the exact root manifest/lock, auth leaf, contract,
controlled provider and normal helper files named in the frozen bindings. From
the repository root, supply canonical absolute paths:

```sh
python3 -I -B spikes/hdfs-pure-rust-client/app-auth-normal/assemble.py \
  --repository /absolute/path/to/prisena \
  --output /private/tmp/prisena-app-auth-source-normal-a
```

On Linux use canonical `/tmp` instead of `/private/tmp`. The output must be a
new direct child of that temporary directory and have the prefix
`prisena-app-auth-source-`; existing paths are refused. A failure leaves any
partial private output for explicit inspection and cleanup. It is never reused
or silently removed. No repository file is modified.

The reconstructed `control/build_client.py`, `control/run_fixture.py`, adapter,
locks and provider bytes are the original frozen inputs. Do not rewrite them or
the index to fit a later checkout. A relevant source, manifest or lock change
requires a separately reviewed source cohort and new build/runtime evidence.

## Owned build and normal run

After reviewing the reconstructed controls, the owner may invoke them with
Python `-I -B` and explicit existing task-owned cache and Docker paths. The builder
requires `--application-root`, `--output`, `--cargo-home`, `--docker-config`,
`--docker-cli`, `--docker-socket`, and optionally `--target-cache`. It builds only
`prisena-hdfs-app-auth-normal-client`, locked/offline for
`aarch64-unknown-linux-gnu` using Rust1.98.1 and static CRT. It executes no client.
It verifies both frozen inputs and the182 actual application bindings before and
after the build, then binds the actual binary and static ELF facts.

The runner requires `--repository`, a fresh
`--case /private/tmp/prisena-app-auth-hdfs-case-normal-a`, `--binary`,
`--build-receipt`, `--module-build`, `--server-build`, and the three explicit
Docker arguments above. It accepts only the new application's exact build/source
receipts. It retains the owned normal Hadoop3.5.0 one-NN/one-DN fixture and
controlled server artifacts, with no external network or published ports. The
client and its authentication are Rust; infrastructure Java and kinit only
prepare and seed the disposable services. Only fixed public JSON receipts and
bounded compiler diagnostics may be inspected; raw service/authentication/reader
logs remain private.

The application leaf's public `confirm_keytab → prepare → begin → run` path
acquires exact type20 NN/DN services through externally owned Host IO. Unchanged
normal reader helpers verify the346300-byte Parquet oracle,6 ordinary blocks,
5 ranges totaling1133 bytes,13 DN EOFs, actual NN/DN privacy and stable metadata.
This full-file comparison is a finite test oracle; it does not add application
staging. The historical two-RPC metadata helper is not the production
getLocatedFileInfo source witness or the new async directory leaf.

The77-package normal lock selects72 external identities from the application's
lock, including sha2 0.11.0 and libc0.2.189. The selected provider feature tree
adds only libc's existing default/std features for the actual Tokio/socket2
transport compared with the auth-only selection; it is not the full application's
feature or build identity. Source assembly, Linux component success and prior
normal receipts do not qualify native vault import, Host/Reader confinement,
macOS HDFS, directory browsing or application Parquet Open/Preview/SQL. Those
stages retain their separate acceptance requirements.
