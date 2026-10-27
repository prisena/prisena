# Normal receiver consumer source contract

This is a future normal execution definition, not an outcome record. It uses
the [actual receiver interface](../README.md), whose private participant owns
and validates the actual server context. [ADR-0231](../../../../docs/decisions/0231-maintain-controlled-java-cohorts-for-hdfs.md)
permits maintained implementation work; historical fixture runtime/module
bindings here remain experimental, not an adopted delivery cohort.

## Public normal protocol and source basis

The established Kerberos exchange follows [RFC4752 section3.1](https://www.rfc-editor.org/rfc/rfc4752.html#section-3.1):
consume the actual final client null/zero output as an empty SASL response, then
offer and select auth-conf using integrity-only four-byte messages. The server
advertises65536; the approved finite client cap512 is `04 00 02 00`, with no
authorization suffix. The u24 values limit the opposite sender's protected
token, excluding the [RFC4422 section3.7](https://www.rfc-editor.org/rfc/rfc4422.html#section-3.7)
application length prefix. Actual confidential wrap limits and MessageProp
privacy/QOP/supplementary status are checked before bytes are accepted.

The retained [normal RFC source note](../../../hdfs-jdk-metadata/rfc4752-positive/SOURCE.md)
and [JDK source audit](../../../../docs/research/hdfs-jdk-gss-metadata-20261027.md)
own the existing primitive/API provenance. This consumer adds Hadoop SUCCESS
envelopes, including the final empty SUCCESS after selection, real loopback
streaming and the actual receiver's public logical request methods. It does not
invoke a standalone metadata fixture or access the transferred context again.

The existing [framing inventory](../../framing/source-inventory.json) retains
official Hadoop3.5.0 inputs at Apache commit
`dbcc7cd797100e6b32cd84f85b53a5193a5f9af0`:

| Retained source | SHA-256 | Use |
| --- | --- | --- |
| [datatransfer.proto](../../framing/upstream/datatransfer.proto) | `ce48b55ed3adcb553c98474f43a38c030e158f2ecba69a318e0c33375ad851f6` | Generated SUCCESS/READ_BLOCK/header/ack messages and enum values. |
| [hdfs.proto](../../framing/upstream/hdfs.proto) | `91a34ac0529968fce689d38977c95ddb529b7c86d37a6ef7a989a0a9999d21af` | Public ExtendedBlock fields. |
| [DataTransferProtocol.java](../../framing/upstream/DataTransferProtocol.java) | `c765d796000d7165970e5e3f7bf0a41d6f6321602ff6904e36d8563cb027d276` | Protocol version28. |
| [Receiver.java](../../framing/upstream/Receiver.java) | `ae5e2bdb68a51c8129485cc88feb0638d11e13e34516b133ecb437480e29f63e` | Original request handling reference; the test calls the separately named receiver. |

Actual generated class/JAR origins must match the exact compile cohort and the
new receiver JAR. Merely retaining these source hashes is not that artifact
proof. Complete Java/native/default paths remain unqualified by this normal
fixture, including the broader network/provider/lifetime closure.

## Independent public payload oracles

The generated first READ_BLOCK declares pool `public-pool`, block7, generation9,
numBytes64, client `normal-public`, offset3 and requested length5. The second
uses offset11/length7. Both request checksum handling and contain no block token.
The receiver's public methods must expose those exact declared fields and the
subsequent CHECKSUM_OK/SUCCESS acknowledgements. These are fictional parser
inputs, not a claim that an HDFS token was checked or a block read.

The first returned public payload is the byte sequence00..ff repeated four
times and then00,1025 bytes, with independent literal SHA-256
`b3981d93eeb64aa900f3e48cfcd48e9bbc89b77732c49ea201c93656c62b6a09`.
The second is ASCII `P` followed by bytes00..1f,33 bytes, SHA-256
`732dbe7de87dd8fc780d6109dc188a907821af2c54012974f989cd12399c2c91`.
The public consumer checks those fixed hashes against real unwrapped bytes;
it does not calculate an expectation from receiver chunking or framing code.

The first body spans three normal confidential records, with a generated ack
sent only after its response. One1025-byte public output write must yield at
least three actual records because each token is at most512 bytes. A second
response exercises single-byte then array writes through the same public stream
adapters. The client half-close precedes stable clean EOF; successful actual
thread joins and close/dispose returns are required. No malformed input,
authentication failure, tamper, replay, reordering, sanitizer or fault experiment
is an input to this proof. No compiler/setup failure is called a behavioral RED.
