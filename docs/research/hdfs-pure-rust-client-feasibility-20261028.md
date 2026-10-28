# Pure-Rust native HDFS client feasibility

2026-10-28. Research and an excluded API prototype for
[Assess a pure-Rust native HDFS Kerberos client](https://github.com/prisena/prisena/issues/850).
The owner asked to avoid Java and try pure Rust, then explicitly clarified:
Prisena's client and authentication should be pure Rust; Docker may use Hadoop
and the existing server patches. New work stays in an independent worktree.
This is permission to investigate and prototype, not application dependency
adoption or a new claim of HDFS support.

## Finding and actual result

A pure-Rust client is plausible: `hdfs-native` can receive a different internal
SASL backend, and the candidate `krb5` library has service-ticket GSS initiation,
RFC4121 message protection and actual selected message-key type access.
The [excluded external API probe](../../spikes/hdfs-pure-rust-client/README.md)
now passes Apple Silicon `cargo check` and Clippy with warnings denied; its
[verification record](../../spikes/hdfs-pure-rust-client/VERIFICATION.md) binds
the actual inputs and narrow result. The later [normal Docker integration](../../spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md)
now passes actual pure Rust keytab AS/TGS, NN/DN GSS privacy and full/range
reads against the permitted Hadoop server cohort. The app remains without HDFS
activation.

The [finite Rust RFC4752 mechanism](../../spikes/hdfs-pure-rust-client/mechanism/README.md)
is now implemented as another excluded library and also passes check/Clippy.
Its [separate source verification](../../spikes/hdfs-pure-rust-client/mechanism/VERIFICATION.md)
covers state, limits, directional sequence and fatal-state code only. The later
Docker run exercises that unchanged mechanism through actual NN/DN transports;
secure import/secret-owner changes remain unimplemented.

The existing Hadoop/DataNode/JDK server cohort remains permitted infrastructure
under the clarification. Removing Java and MIT from the client does not remove
those server artifacts or transfer the old client's qualification to a new one.
The native hdfs://, explicit keytab/vault, Host-only KDC acquisition, service-only
Reader, enctype20, dual privacy plus cryptographic integrity and no-downgrade
requirements survive. No gateway, WebHDFS or full-file staging is substituted.

## Fixed candidate sources

| Component | Source identity | Scope |
| --- | --- | --- |
| Rust Kerberos/GSS candidate | krb5 1.0.0, Git `cfb5cae9561349eb4067015c60421977cfd066de`; registry archive SHA256 `88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09` | Excluded prototype dependency only |
| HDFS backend source reference | hdfs-native v0.14.7, Git `c4e865b062ec69da9dff882e02f46923f0d0bdad` | Focused production-source research; not added to the app or prototype dependency graph |
| Hadoop compatibility reference | 3.5.0, Git `dbcc7cd797100e6b32cd84f85b53a5193a5f9af0` | Server protocol source analysis and the separately recorded normal Docker cohort |

The516135-byte krb5 registry archive matches its index checksum and published
VCS identity. Comparing registry and Git archives found139 byte-identical paths;
Cargo normalization explains its manifest difference, and Cargo.toml.orig equals
the original Git manifest. Full archive/notice material remains retained locally;
these facts do not establish publisher trust or a cryptographic audit. The
manifest declares MIT OR Apache-2.0 and Rust1.85, with no default feature, build
script or proc macro in krb5 itself. Its optional tokio, SPAKE-NIST and PKINIT
features stay off in the API probe. [Fixed manifest](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/Cargo.toml),
[index identity](https://api.github.com/repos/rust-lang/crates.io-index/git/blobs/8699cb70950b184e7e6bc91c0b225aeb9f055d12),
[registry archive](https://static.crates.io/crates/krb5/krb5-1.0.0.crate).

Pure Rust here concerns the Kerberos/GSS implementation and absence of a client
JVM or MIT/Heimdal library. Ordinary macOS OS interfaces such as libc and
CoreFoundation remain in the resolved graph. The API check does not link a final
application binary and supplies no complete native-library distribution proof.

## Kerberos and message-protection seam

`InitiatorContext::new(&Credentials, flags)` consumes an existing service
credential and clears delegation in the ordinary constructor; KDC acquisition
is a separate API. AP-REP processing verifies the authenticator time echo before
reporting establishment. This supports the intended service-only Reader direction,
but does not implement credential delivery, containment or source authority.
[Initiator implementation](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/initiator.rs#L107).

The message key uses the acceptor subkey when present, otherwise the initiator
subkey. The externally compiled crypto getter reports that selected key's enctype;
`flags()` reports requested flags, not independently negotiated peer services.
The candidate exposes sealed Wrap, MIC and unsealed Wrap used for normal RFC4752
layer negotiation. It returns authenticated sequence/flags/message data but does
not maintain the HDFS caller's expected sequence window. The adapter must own both
directions, include negotiation messages in the sequence domain and admit only
confidential application records. [Context accessors](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/initiator.rs#L251),
[token API](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/token.rs#L449),
[RFC4752](https://www.rfc-editor.org/rfc/rfc4752.html#section-3.1).

Several source gaps prevent direct adoption:

- Credentials and ccache Entry are non-exhaustive types without the needed public
  bounded raw-parts constructor. The public in-memory cache decoder is a generic
  cache parser, tolerates a short trailing entry and is not an exact authorized
  service-set import. Use a controlled checked constructor rather than treating
  an arbitrary ccache as a credential grant. [Credentials](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/client.rs#L314),
  [cache decoder](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/ccache.rs#L314).
- KDC defaults prefer18/17 before20/19. Explicit configuration and actual checks
  must enforce20 at every admitted key role; a requested list or ticket outer
  enctype alone is insufficient. [KDC preferences](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/client.rs#L58),
  [context key selection](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/initiator.rs#L276).
- Key Debug is redacted, but Credentials Debug includes ticket bytes. Cloneable
  private secret vectors and derived-key owners have no explicit zeroizing Drop.
  Fixed nonsecret errors and controlled secret lifecycle are still required.
  [Key](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/key.rs#L13),
  [derived keys](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/token.rs#L856).
- Ordinary Vec allocation, cache/DER admission, aggregate copies and time helpers
  do not implement Prisena funding, complete-input or time-anomaly rules. These
  are source findings; no malformed input or fault test was constructed or run.
  [DER fields](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/der.rs#L253),
  [initiator clock](https://github.com/ddalton/krb5/blob/cfb5cae9561349eb4067015c60421977cfd066de/src/initiator.rs#L153).

## HDFS backend changes remain substantial

The fixed hdfs-native release has a crate-private SaslSession trait for NN RPC,
backed by GSS handles and runtime libgssapi loading. It has no Rust Kerberos feature;
the KMS rustls option changes HTTP TLS only. A controlled fork must replace or
exclude native GSS bindings and the error-type dependency. DataNode's concrete
DigestSaslSession is a separate path and will not change merely by replacing NN
GssapiSession. [SASL seam and DN types](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/security/sasl.rs#L62),
[GSS loader](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/security/gssapi.rs#L97),
[manifest](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/Cargo.toml).

Explicit builder settings do not disable all discovery: configuration first reads
HADOOP_CONF_DIR/HADOOP_HOME, and NN selection calls User::get and can read a token
file even when another explicit credential will be selected. The Reader needs a
narrow supplied-credential interface with none of these ambient paths. Global DN
URL-only connection caching, unjoined tasks, byte-first frame allocations and
absolute deadlines/drain also need their already-planned controls.
[Configuration](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/common/config.rs#L55),
[user discovery](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/security/user.rs#L182),
[connection ownership](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/hdfs/connection.rs#L196),
[DN cache](https://github.com/Kimahriman/hdfs-native/blob/c4e865b062ec69da9dff882e02f46923f0d0bdad/rust/src/hdfs/connection.rs#L863).

## Existing controlled server remains necessary for the retained route

Stock NN RPC selects Kerberos GSSAPI and is a plausible Rust interoperability
target. Stock DataNode defaults to block-token-derived DIGEST-MD5. Hadoop3.5 has
a mechanism-name setting, but its hdfs@0 target and fixed two evaluation calls do
not implement the inspected standard GSSAPI provider's mutual context plus layer
offer/selection sequence. Raw AES/CTR streams add no cryptographic record integrity.
This is a source-derived incompatibility of those concrete stock paths under the
retained policy, not an impossibility theorem for all providers or Rust HDFS.
[NN authentication](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslRpcServer.java#L225),
[DN handshake](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/SaslDataTransferServer.java#L391),
[mechanism selector](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-common-project/hadoop-common/src/main/java/org/apache/hadoop/security/SaslMechanismFactory.java#L37),
[raw CTR stream selection](https://github.com/apache/hadoop/blob/dbcc7cd797100e6b32cd84f85b53a5193a5f9af0/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/protocol/datatransfer/sasl/DataTransferSaslUtil.java#L389).

The owner explicitly permits Docker Hadoop and the existing patches, so the
continued experiment can reuse that server boundary while replacing the tested
Prisena client and authentication code with Rust. This does not approve more Java
client work, a new server identity/key boundary or a weaker stock fallback.

## Next verification steps

1. Qualify the implemented finite Rust RFC4752 source mechanism with an actual
   normal peer exchange after its credential/source gates; type checking alone
   supplies no negotiated protection or interoperability result.
2. Add the controlled bounded service-credential import and secret-owner changes;
   freeze exact source/feature/artifact and actual lifecycle scope.
3. Run only a separately frozen normal positive exchange against the permitted
   Docker/server cohort. Old abnormal validation remains stopped and independently
   unqualified; no new test substitutes for it.
4. Integrate native NN/DN transport and actual bounded ranges, then Host/Reader,
   vault/source/funding and native Parquet/Preview/SQL. None of these application
   stages is completed by the external API probe.
