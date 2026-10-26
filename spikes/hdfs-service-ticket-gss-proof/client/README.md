# Rebuildable native client proof source

This isolated Cargo workspace is a finite GSS experiment. It changes no
application dependency and establishes no application acceptance.

`bootstrap.py` takes an explicit local public archive; it does not download.
It checks the fixed hdfs-native 0.14.6 archive SHA256, all **85** published
files (hash, byte count and mode), then the exact eight-file proof patch and
the complete result. Seven existing files change and `src/security/proof.rs`
is added, giving **86** files. All original Cargo manifests, lockfile, README
and other unpatched files survive unchanged. The published archive declares
MIT licensing in its manifest; it contains no standalone license file to copy.

The original public archive already contains
`examples/kerberos_keytab_probe.rs` (1,641 bytes,
`9188f24b6ea2443cf377f7d309e42d4e93fbfccdabaaaf89bbe67ad5cdf20437`).
It is one of the 85 original files, not an additional proof modification.
The harness builds the dependency library, not that example.

From a fresh checkout, supply absolute archive/output paths:

```sh
python3 spikes/hdfs-service-ticket-gss-proof/client/bootstrap.py \
  --archive /ABSOLUTE/hdfs-native-0.14.6.crate \
  --output /ABSOLUTE/CHECKOUT/spikes/hdfs-service-ticket-gss-proof/client/vendor
```

The output must not exist. Its owner-controlled parent must already exist.
For a separate reconstruction, choose a new owned temporary directory and add
`--compare /ABSOLUTE/EXISTING/vendor/hdfs-native`; comparison checks every file,
hash, length and mode. No existing vendor directory is replaced or deleted.
`reconstruction-record.json` records script/manifests/patch identities and the
entire resulting file inventory; failures retain their owned partial output.

Extraction rejects noncanonical paths, duplicate members, links, devices,
extended/sparse members, unexpected modes and expanded/count/individual-file
bounds. The archive is rehashed through the descriptor used for extraction.
The public `patch` utility applies only the hash-verified patch, with a 30-second
deadline. Python 3.9+ and a compatible POSIX `patch` executable are required.
The MIT builder additionally uses Python 3.9+'s path APIs and targets macOS.

```sh
python3 -m unittest discover \
  -s spikes/hdfs-service-ticket-gss-proof/client -p test_bootstrap.py -v
```

After preparing the explicit MIT artifact and native bridge, use the unchanged
`build.rs` interface to build the harness with its own locked graph:

```sh
PRISENA_PROOF_MIT_PREFIX=/ABSOLUTE/MIT/install \
PRISENA_PROOF_BRIDGE_DIR=/ABSOLUTE/BRIDGE \
cargo build --manifest-path spikes/hdfs-service-ticket-gss-proof/client/Cargo.toml --locked
```

The script does not reproduce binary hashes across output prefixes/toolchains,
start HDFS/KDC, run credentials, or qualify cancellation/budgets. Source-only
reconstruction does not rerun the historical runtime matrix.
