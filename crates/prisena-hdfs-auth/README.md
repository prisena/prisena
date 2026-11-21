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
earlier prototype. The inventoried `krb5 =1.0.0` source is selected for the
provider key-shape and checked acquisition tests. The provider's stock profile
borrows the current keys, acquires one exact same-realm NameNode service
ticket, and keeps it with the TGT in an opaque Host owner. Host transport and
native input are tracked in
[#1148](https://github.com/prisena/prisena/issues/1148) and
[#1150](https://github.com/prisena/prisena/issues/1150).

From the repository root, verify the published crate inventory and run the
locked adapter checks.

```sh
python3 -I -B third_party/krb5/verify-source.py --archive /path/to/krb5-1.0.0.crate
cargo test --locked -p prisena-hdfs-auth
cargo clippy --locked -p prisena-hdfs-auth --all-targets -- -D warnings
```

The ignored `isolated_mit_kdc_issues_tickets_for_each_aes_profile` test uses
`PRISENA_TEST_KDC_ADDRESS` for a disposable loopback MIT KDC and
`PRISENA_TEST_KDC_KEYTABS` for its private fixture directory. Use realm
`PRISENA.TEST`. Give each `client17` through `client20` a single random key
for the corresponding enctype, require preauthentication, and export
`client17.keytab` through `client20.keytab`. Give each corresponding
`nn17/node.prisena.test` through `nn20/node.prisena.test` a key and the MIT
`session_enctypes` string for the same enctype. Set `krbtgt/PRISENA.TEST` to
issue enctype 18 session keys. Add an enctype 18 `client-no-preauth` with
preauthentication optional and export `client-no-preauth.keytab`. The test
verifies the four service ticket and session key types, the independent TGT
session type, expiry, wrong-key refusal with or without required preauthentication,
and unknown-service refusal through the provider's caller-supplied exchange.

```sh
cargo test --locked -p prisena-hdfs-auth isolated_mit_kdc_issues_tickets_for_each_aes_profile -- --ignored
```
