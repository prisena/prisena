# Normal-only public service wrappers

These three authored sources are uncompiled and unexecuted preparation for one
owned local integration fixture. They supply no server, authentication, lifecycle
or application acceptance. The source cohort must bind them before compilation
or execution.

Each service runs in its own JVM. `NormalNameNodeService` calls the exact Hadoop
3.5.0 public `NameNode.createNameNode`, `stop` and `join` APIs. The immutable
[NameNode source](upstream/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/NameNode.java)
is indexed in [the normal API inventory](source-inventory.json).
`NormalDataNodeService` calls public `DataNode.createDataNode` and `shutdown` in
[the actual controlled derivative](../derivative/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/datanode/DataNode.java).
It does not call the package-private DataNode join or install a private observer.
The enabled derivative owns its actual acceptor/controller joins; the fixture
parent must separately wait for the real service JVM to exit.

The wrappers accept no arguments and explicitly read only
`/state/hdfs-conf/core-site.xml` and `/state/hdfs-conf/hdfs-site.xml` through a
Configuration with default-resource loading disabled. Referenced TLS resources,
classpath, Java properties, tools and all generated private configuration still
need their own exact runtime cohort; these wrappers alone do not prove a complete
configuration/provider/native source closure.

After public creation returns, a fixed marker reports that observation, not
NameNode readiness, DataNode registration or successful protection. The private
parent pipe then supplies exactly `STOP` plus newline and EOF. The wrapper calls
normal stop once, and reports its actual return. NameNode additionally calls its
public join; that original method swallows an InterruptedException. The intended
normal controller does not interrupt the wrapper thread, and a join-return marker
supplies no all-outcome interruption guarantee. Independent actual child waits
remain mandatory.

A failed call is never retried to infer cleanup. A failure before normal stop
begins triggers one cleanup attempt for a returned owner, preserving the primary
failure and any cleanup failure. A startup that never returned an owner supplies
no wrapper ownership of hidden partial resources. The enabled DataNode source
separately covers its constructor and daemon-start rollback. Original helper
suppression, partial provider allocation and complete producer/native funding
remain open qualification gates. No marker grants erasure, account-zero, stopped
validation, ordinary-client coexistence or application/native acceptance.

Formatting the fresh NameNode storage is a separate normal child operation;
it is deliberately absent from the long-lived wrapper because the original
format entry terminates its process. Services and private state must be retained
until their actual processes have ended; source preparation itself creates no
credentials, storage or listeners.
