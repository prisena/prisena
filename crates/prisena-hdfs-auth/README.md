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
Host adapter. `acquire_nameservice` checks the original Credential Binding
against the borrowed Vault record. It borrows every admitted AES key at the
current version and acquires one TGT. It uses that TGT for an exact, same-realm
ticket for each distinct configured NameNode service. Endpoints with the same
service share the opaque tickets. The earliest expiry bounds the ordered group.
`acquire` selects the same checked path for a single configured NameNode.
Native Vault input is verified in [#1150](https://github.com/prisena/prisena/issues/1150).
The remote development selection reuses the ticket owner per Storage Session
for Check and browsing. [HDFS Connections](../../docs/HDFS_CONNECTIONS.md)

The native Vault payload preserves the `PSHK` version 1 layout from `71f2d41a1`.
The four-byte magic and version are followed by two big-endian 32-bit lengths,
the explicit client spelling and the complete admitted keytab. Both the input
and encoded payload use zeroizing storage. Borrowing a stored payload checks
the entire envelope and keytab against the expected client before returning a
view tied to the original payload.

The adapter uses the original HDFS operation for its deadline, cancellation and
request, attempt and wire-byte limits. It tries the configured KDCs in order.
A failed connection can advance to the next frozen address. An EOF before the
first reply byte can advance to the next KDC. Any partial reply failure ends the
login. The first complete reply pins the numeric peer through AS and all TGS requests. The
ticket owner records that peer and its configured ordinal. The four-byte prefix,
reply cap and remaining wire allowance are checked before allocating the reply
body. Terminal failures retain the fixed provider category or the original HDFS
operation reason. [ADR-0245 D-H6 and D-H7](../../docs/decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)

From the repository root, verify the published crate inventory and run the
locked adapter checks.

```sh
python3 -I -B third_party/krb5/verify-source.py --archive /path/to/krb5-1.0.0.crate
cargo test --locked -p prisena-hdfs-auth
cargo clippy --locked -p prisena-hdfs-auth --all-targets -- -D warnings
```

Use the [owned Kerberos fixture and NameNode test environment](../prisena-hdfs-nn/README.md)
for the Host ticket-group proof. Provision these test services in the fixture's
disposable KDC.

```sh
for peer in unavailable peer-3 peer-4 peer-5 peer-6 peer-7 peer-8; do
  docker exec --env KRB5_CONFIG=/state/conf/krb5.conf \
    --env KRB5_KDC_PROFILE=/state/conf/kdc.conf prisena-hdfs-kerberos-acceptance \
    kadmin.local -q "addprinc -randkey hdfs/$peer.prisena.test@PRISENA.TEST"
done
cargo test --locked -p prisena-storage-access --features hdfs-kerberos,loopback \
  stock_kerberos_nameservice_shares_the_bound_ticket_group -- --ignored
```

Run with integrity and privacy. Each fixture run adds two AS logins and ten
service tickets across the two groups. One group has two distinct services
and a repeated endpoint service. The other has eight distinct services.
Both reuse the successful NameNode connection for later listings.

The ignored `isolated_mit_kdc_issues_tickets_for_each_aes_profile` test uses
`PRISENA_TEST_KDC_ADDRESS` for a disposable loopback MIT KDC and
`PRISENA_TEST_KDC_KEYTABS` for its private fixture directory. Use realm
`PRISENA.TEST`. Give each `client17` through `client20` a single random key
for the corresponding enctype, require preauthentication, and export
`client17.keytab` through `client20.keytab`. Give each corresponding
`nn17/node.prisena.test` through `nn20/node.prisena.test` a key and the MIT
`session_enctypes` string for the same enctype. Export their service keytabs as
`nn17.keytab` through `nn20.keytab`. Set `krbtgt/PRISENA.TEST` to
issue enctype 18 session keys. Add an enctype 18 `client-no-preauth` with
preauthentication optional and export `client-no-preauth.keytab`. Add
`nn-mixed/node.prisena.test` with an enctype 20 key and enctype 17 session
keys, and export `nn-mixed.keytab`. The test
verifies the four service ticket and session key types, the independent TGT
session type, expiry, wrong-key refusal with or without required preauthentication,
and unknown-service refusal through the Host TCP adapter. Four endpoints close
before replying so the test can verify the configured order, the winning peer
and its reuse across the remaining exchanges.

With those tickets and a fixture GSS acceptor the test checks mutual
authentication, independent ticket and session enctypes, integrity and privacy
token lengths, exact service identity, unique authenticator times, expiry at
reply admission and terminal refusal of malformed AP-REP. The NameNode SASL negotiation
tests exercise all three protection levels, including signed offers and
minimum-protection refusal, sequence checks, per-enctype limits and expiry. The
stock Hadoop RPC path is tracked in [#1149](https://github.com/prisena/prisena/issues/1149).

```sh
cargo test --locked -p prisena-hdfs-auth isolated_mit_kdc_issues_tickets_for_each_aes_profile -- --ignored
```
