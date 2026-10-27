# Normal two-TCP public consumer source

**Authored source only; not compiled, authenticated or executed.** The
[consumer](client-src/prisena/fixture/CoexistenceNormal.java) is an excluded
normal fixture over one real NN/DN storage namespace. Root owns the separate
service wrappers/controllers; these sources grant no application, native,
shipping, source-closure or all-outcome cleanup acceptance. They neither import
an older mixed-case runner nor define adverse/fault variants.

## Exact public seam and inputs

Run the separately compiled `prisena.fixture.CoexistenceNormal` with four
explicit arguments: read-only local oracle, fresh owned HDFS path, full client
principal and private fixture keytab path. This is a future invocation, not an
executed command. The HDFS path must match
`/prisena-tests/coexistence-<1..64 ASCII letters/digits/hyphens>/proof.parquet`.
It is created with `overwrite=false`, block size65536 and replication1.

The consumer uses `Configuration(false)` and only
`/state/hdfs-conf/core-site.xml` and `hdfs-site.xml`. The exact normal cohort
requires NN `hdfs://127.0.0.1:19100`, advertised stock `127.0.0.1:19966`, mapped
GSS `127.0.0.1:19968`, complete `dn/localhost@REALM`, explicit Kerberos/privacy,
`io.bytes.per.checksum=512` and `dfs.checksum.type=CRC32C`. Client and DN realms
must match. Java requires explicit Subject-only GSS, Java/native=false and
referrals disabled. The private consumer configuration selects the official
DistributedFileSystem implementation; it never changes a process-global
mechanism/provider, receives a default profile or calls a default login getter.

Use the original client classpath without server derivative JARs or module
overlays. Root's runtime class-origin checks must bind actual classes/tools/JARs;
an expected class name is not distribution provenance. Explicit private keytab
login intentionally obtains the normal fixture client's TGT. This is not the
production service-ticket-only Reader credential boundary.

The original [source inventory](source-inventory.json) binds24 immutable
Apache Hadoop3.5.0 Java files at commit
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`, including the actual public
FileSystem/DistributedFileSystem/LocatedBlocks/Sender/PacketHeader/DataChecksum
APIs. File responses are checked against nonrecursive Git-tree mode/blob/size
and their Git blob bytes. Original `DFSClient.java` has upstream100755 and is
retained0755; other selected originals retain their recorded modes. No original
source is modified or executed by inventory creation. Hadoop LICENSE/NOTICE,
UGI, Peer, conversion/caching helpers and protobuf schemas are explicit existing
borrowed inputs, without duplicate source copies. These finite sources are not
complete Hadoop/JDK/native/license closure or source-to-vendor-binary equality.
Sender/PacketHeader and several client helpers expose public Java members but
carry upstream Private/Evolving audience markings; their use is frozen to this
exact experiment, not adopted as a stable public product library contract.

## Ordinary public API and independent oracle

The read-only oracle is the unchanged346300-byte tracked Parquet, fixed SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
It is checked through a bounded local read before any HDFS write. The ordinary
client uses original public APIs under its explicit keytab UGI: create, full
write, actual output-close return, file status, full sequential read, five
seek/readFully plus positioned-read windows on one public input stream, and a
fresh open/full readback. Positioned reads must preserve the stream's actual
position. Full bytes and all windows compare with that independent local
oracle; no expectation is derived from the server or GSS framing implementation.
Before writing, successful read-only public isInSafeMode/getDataNodeStats calls
must observe a ready NN and the one advertised stock DN within a30s/300-query
normal readiness loop. These are valid normal API queries, not socket probes or
failed-authentication variants; CREATE_RETURNED alone is insufficient readiness.

This proves public-stream reuse if run successfully. It intentionally reports
ordinary TCP reuse unqualified; a reused Java object alone is no socket-cache
observation. The consumer performs no deletion or write outside its fresh path.

`DistributedFileSystem.getLocatedBlocks(Path,0,length)` is a verified public
3.5.0 API and supplies real NN block/token metadata. The consumer requires a
closed non-striped, non-corrupt six-block file, one real location per block,
contiguous exact coverage, nonempty bounded token identifier and32-byte block
token password, and the actual advertised stock IP/port. Token bytes remain
private and are never printed, hashed into a receipt or exported.

## Real GSS DataXceiver/BlockSender path

One actual owning thread creates one explicit initiator credential/context and
socket, with exact principal-name/mechanism OIDs. It rejects preexisting public
Subject GSSCredential wrappers to avoid disposing a borrowed acceptor/initiator
SPI. It checks actual identity/mechanism/safe service flags and retains the
same context through every protocol and data operation. No acquiring delegation
getter, private getter or secret-export inquiry is used.

The complete normal Hadoop/RFC4752 exchange requires magic, actual mutual GSS
completion, actual null/zero client output as an empty adapter SUCCESS,
integrity-only auth-conf offer/selection with clear QOP/status, and the final
empty Hadoop SUCCESS. Its client receive cap is512 encoded token bytes; the
server advertises65536. The opposite-direction limit excludes the four-byte
record prefix. Actual confidential wrap limits and every per-message
privacy/QOP/supplementary status precede record publication or exposure.

The five file windows are `(0,4)`, `(17,1025)`, `(65520,32)`, `(131056,64)` and
`(346292,8)`. They become seven actual block-relative READs through the official
public `Sender.readBlock`, all over that one context/socket. The first two
reuse the same block and connection; later requests cover real block crossings
and the final block. Valid NN block tokens travel on each real request. There
is no stock-port retry, alternate route, inferred mapping or server observer
hook.

Public BlockReaderRemote is inventoried but not invoked: its close transfers
Peer ownership to a background PeerCache or closes it, and its ack helper
swallows IOException. To preserve the exact caller-confined context and
truthful ack writes, the consumer reads bounded original protocol prefixes,
uses public PacketHeader.setFieldsFromData/sanityCheck and DataChecksum's actual
CRC32C verifier, and synchronously writes CHECKSUM_OK without ignoring failure.

A real bounded BlockOpResponse must be SUCCESS with checksum metadata. HDFS
packets are continuous bytes across GSS record boundaries. Each packet prefix
is checked before body allocation: packet4..131072 bytes,
protobuf header at most the official maximum, data0..65536, at most512 packets
per READ, exact checksum/data lengths, contiguous offsets, increasing sequence,
and an actual terminal empty packet. The actual CRC32C bytes are checked before
the requested checksum-aligned subrange is copied into its at-most1025-byte
result. The final ack is written and flushed before a later READ; seven ack
writes are not a separate server-side ack-observer count.

The application layer admits at most4096 wraps and4096 received records,
at most1MiB received encoded token bytes, one retained decoded record at a time
and at most65536 decoded bytes/record. Control bodies are at most64KiB,
aggregate256KiB/eight envelopes. Reads have actual10s socket timeouts and the
normal handshake checks its10s monotonic deadline around work. Socket read
timeouts and passive deadline checks do not bound every provider/native call
or a socket write; root's separate finite process owner is required. These
limits provide no original allocation payment or all-outcome resource proof.

## Public result and normal ownership

The only marked public stdout line is `PRISENA_NORMAL_CLIENT ` followed by one
fixed JSON object, schema `prisena-two-tcp-normal-client-v1`. It contains normal
observed flags/counts and fixed stage/exception-class fields. Root must retain
raw Hadoop/provider diagnostics privately and export only that validated object;
no raw tokens, credentials, keys, error messages/causes or logs are receipt data.

`expectedOracleSha256` and `expectedFileBytes` are expected constants;
`oracleValidated` is an observation. `sameGssConnection` is true only after the
one negotiated owner completed seven READ/ack writes and returned from its
normal close. `ordinaryTcpReuseQualified`, `actualNn20Qualified` and
`applicationAcceptance` remain false. DN source/module/class-origin and actual
runtime evidence belong to root's combined cohort, not this authored source.

Normal completion half-closes client output, observes server EOF, closes the
socket, disposes the context and only then disposes the explicit credential.
Filesystem close precedes keytab UGI logout. A failed/uncertain construction or
close retains up to four distinct actual owners, forbids automatic cleanup
retry and prevents logout from erasing borrowed obligations. Normal success
also requires explicit successful ordinary stream closes. If an ordinary stream
close is uncertain, its actual handle is retained and FileSystem.close is
skipped while retaining the filesystem/UGI: the stock DFSClient close helper
would otherwise retry output close and suppress its IOException. Unknown owners
cannot be normalized by that second attempt or followed by logout. Normal success
requires every recorded close/logout return; process exit/reap, server stop,
producer/native quiescence and state/container cleanup remain separate outer
observations. No malformed/authentication-failure/fault/death behavior is run
or qualified by these normal definitions.
