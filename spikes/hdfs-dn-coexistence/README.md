# Controlled DataNode component prerequisites

This excluded source tree prepares the independent ordinary/GSS listeners
selected in [ADR-0230](../../docs/decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md).
It is outside the application workspace and supplies no HDFS application
capability or installed server derivative. The owning task is
[Build and verify separate GSS DataNode listener coexistence](https://github.com/prisena/prisena/issues/826).

The [framing module](framing/README.md) implements separately named byte/protobuf
readers for the future GSS route. Its actual generated Hadoop message parsers
follow bounded schema-aware preflight. Its pure tests do not establish a GSS
context, wrap/unwrap data, start HDFS/KDC or connect either listener. The
[server contract](../../docs/HDFS_CONTROLLED_DATANODE.md) and
[execution plan](../../docs/HDFS_IMPLEMENTATION_PLAN.md) retain all integration,
ordinary-client, identity/protection, resource and native acceptance gates.

The [lifecycle module](lifecycle/README.md) adds a shared finite admission owner
with opaque listener roles and exclusive real-worker ownership. Known peer close
cannot refund a running worker; actual join and settled resource ownership precede
retirement. Pure Pipe/Thread consumers qualify only that local controller.

Actual listener/receiver wiring, shared throttlers, transactional whole-DataNode
startup/drain, service identity and positive coexistence remain separate work.
The historical replacement-class proof is unchanged. No earlier authentication
result transfers to these component artifacts.

The [GSS receiver integration module](integration/README.md) now implements the
actual participant/control/protected-stream interface and a narrow real Hadoop
DataXceiver/Receiver source derivative. Its [verification ledger](integration/TESTING.md)
records source-bound compiler controls and one genuine healthy Java receiver
exchange, including final Hadoop SUCCESS, bounded READ/ack, chunking/reuse and
actual cleanup. These artifacts do not enable the new DataNode listener or
qualify HDFS storage/token authorization, ordinary-client coexistence, full
source/resource/native or application gates.
