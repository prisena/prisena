# HDFS authentication

`confirm_keytab` checks already-borrowed bytes for an explicit HDFS client
principal. It checks the complete version 2 inventory before selecting an entry.
The parser caps input at 45 KiB, with up to 256 record headers and 64 live entries.
The caller owns the input for the duration of the check.

The realm, components and ordinary principal name type must match exactly.
Selection starts at that identity's highest nonzero key version, including
entries for unsupported enctypes when finding the version. Each AES entry at
that version must have its exact width and occur once. Preference is 20, 19,
18, then 17. The return value contains the version, ordinal, enctype and sizes.

The parser matches `crates/prisena-hdfs-auth/src/keytab.rs` at `71f2d41a1`.
[`keytab-source.json`](keytab-source.json) records its derivation from the
earlier prototype. The complete, inventoried
`krb5 =1.0.0` source from the same commit is selected for the provider key-shape
tests. The KDC acquisition and native input milestones are tracked in
[#1148](https://github.com/prisena/prisena/issues/1148) and
[#1150](https://github.com/prisena/prisena/issues/1150).

From the repository root, verify the published crate inventory and run the
locked adapter checks.

```sh
python3 -I -B third_party/krb5/verify-source.py --archive /path/to/krb5-1.0.0.crate
cargo test --locked -p prisena-hdfs-auth
cargo clippy --locked -p prisena-hdfs-auth --all-targets -- -D warnings
```
