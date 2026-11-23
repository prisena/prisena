# HDFS Connections, mounts and activation

## Connections on the remote development selection

Set `PRISENA_BUILD_CONFIG=build-configs/loopback-development.json` for the
native app and open **Connections** from the Activity Bar. Create an HDFS
Connection with a display name, an authentication method and one to eight
ordered NameNode endpoints for the same nameservice. Enter the explicit host
and port of each NameNode. SIMPLE sends the configured user name in cleartext and
uses no Vault credential.
[Build selection](BUILD.md#selection)

For Kerberos, enter the realm, complete client principal, ordered KDC endpoints
and a complete service principal for each NameNode. **Import keytab and save** opens Vault
setup or unlock when needed, then a macOS confirmation of the exact client and
a native file picker. Cancel either step to keep the original Connection. A
successful save stores the validated keytab locally in the encrypted Vault.
Editing a saved Kerberos Connection requires a fresh keytab selection. Deleting
the Connection revokes its Binding immediately and queues cleanup if the Vault
is locked. The form shows the saved principals and endpoints without starting a
network operation.
[Credential Vault](CREDENTIAL_VAULT.md#hdfs-keytabs)

Under **Advanced HDFS settings**, choose the minimum protection and whether to
use the advertised DataNode IP addresses or hostnames. An optional allowlist
restricts effective DataNode endpoints, including the result of any explicit
mapping. The Host resolves the effective endpoint after this check. With
**Follow cluster**, an unprotected SIMPLE cluster is permitted. **Require
integrity** and **Require privacy** refuse its unprotected links.
[HDFS V2 fields and bounds](ARCHITECTURE.md#hdfs-connection-configuration-v2)

Choose **Add Path** to save an absolute HDFS directory. Enter a literal path
such as `/browse`. Percent escapes are literal text. Path validation rejects
parent traversal, reserved namespaces and excess UTF-8 bytes. Saving, loading
and recovering Connection and Mount settings are local operations.

## Import Hadoop client configuration

In a new HDFS Connection, choose **Import Hadoop XML**. Select
`core-site.xml` and `hdfs-site.xml` in the window's native file pickers.
The importer reads each selection before opening the next picker.
The import opens the draft with its ordered NameNodes and Advanced HDFS
settings visible. The selected nameservice seeds the editable display name.
Enter the SIMPLE user name or the Kerberos client principal and KDC endpoints.
With Kerberos, use **Import keytab and save** to supply the credential
through the Vault. Review and edit the draft before saving. Import, editing
and saving are local. Start a **Check Connection** to contact the cluster.

The subset accepts regular UTF-8 XML files up to 256 KiB each. Both use a
`configuration` root and `property` entries with plain `name` and `value`
fields. Supported properties can appear in either file. The importer refuses
conflicting values for a supported property, DTDs, XML includes and Hadoop
variable substitutions in supported values. It accepts up to 32 declared
nameservices. Each nameservice and NameNode identifier is at most 128 ASCII
bytes. Supported property names and values are limited to 300 and 4,096 UTF-8
bytes after trimming.

| Supported properties | Draft values |
| --- | --- |
| `dfs.nameservices`, `fs.defaultFS` | A single declared nameservice, or the declared name picked by its logical `hdfs://` URI. |
| `dfs.ha.namenodes.<nameservice>`, `dfs.namenode.rpc-address.<nameservice>.<id>` | One to eight NameNode hosts and ports in the listed order. A single named NameNode can use `dfs.namenode.rpc-address.<nameservice>`. |
| `hadoop.security.authentication`, `dfs.namenode.kerberos.principal` | SIMPLE or Kerberos. In Kerberos, a per-NameNode principal takes precedence over the nameservice and global values. An `_HOST` instance can use the literal lowercased DNS RPC hostname. The imported service principals supply one shared realm. |
| `hadoop.rpc.protection`, `dfs.data.transfer.protection`, `dfs.encrypt.data.transfer` | The form shows the NameNode and DataNode protection choices independently. Transfer encryption sets the DataNode choice to privacy. For Kerberos, **Require privacy** starts selected when both links specify privacy alone. **Require integrity** starts selected when the DataNode specifies integrity alone and the NameNode choices all include integrity. Other combinations start at **Follow cluster**. |
| `dfs.client.use.datanode.hostname` | Use advertised hostnames when true and IP addresses otherwise. |

The shared minimum is editable. AES/CTR DataNode privacy supplies
confidentiality. Mixed DataNode integrity and privacy choices start at
**Follow cluster**.

[Hadoop HA configuration](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-hdfs/HDFSHighAvailabilityWithQJM.html) ·
[Hadoop protection settings](https://hadoop.apache.org/docs/r3.5.0/hadoop-project-dist/hadoop-common/SecureMode.html)

## Check and browse HDFS

Unlock the Credential Vault before retrying a Check or browsing request
that was refused while the Vault was locked. The Host applies this lock
across Storage Sessions, including SIMPLE Connections.
[Credential Vault](CREDENTIAL_VAULT.md)

**Check Connection** starts a fresh session. The client tries another configured
NameNode on Standby or connection failure, within the operation's attempt and
deadline limits. A successful Check shows the responding configured endpoint.
A successful SIMPLE response
shows **No protection** and an **Unencrypted link** warning. A Kerberos response
shows the authenticated service principal, service-ticket encryption type and
the actual authentication, integrity or privacy protection. The DataNode is
**Unobserved** in this Check. A successful Check replaces the current Storage
Session and lets admitted work drain. A rejected Kerberos credential pauses
its Binding until an explicit Check succeeds or the keytab is replaced.
Other refused or canceled candidates leave the current session in use.
Each Connection admits four sign-ins per rolling 60 seconds across Checks and
Kerberos session acquisition. A sign-in obtains one TGT and the exact tickets
for each distinct configured service through its answering KDC. Path checks and browsing
reuse the group until its earliest ticket expires.

**Check Path** stats the saved directory and reads its first listing batch
under the directory envelope. Its result is tied to the checked settings
Revision and path. Choose **Open in This Window**, then **Connect** in
Explorer, to list the mounted directory. Expand directories and refresh
explicitly. A traversal inspects at most 10,000 entries and displays at most
5,000. Explorer reports partial coverage when it reaches a bound. File Open,
Preview and SQL use the same Storage Session for SIMPLE and stock Kerberos.
The file's Revision records the NameNode that issued its file witness.
[Open a file from Explorer](HDFS_REMOTE_READING.md#open-an-observed-hdfs-file)

An access edit durably saves a new Connection Revision. Explorer retains the
previous rows until a browsing gesture binds the Root to the new Revision.
An old NameNode call already dispatched can finish under its original
deadline. Editing a mounted path assigns a new Root ID and keeps the Mount
ID. Removing the active Mount removes its Root from Explorer. Deleting the
Connection revokes its sessions, including earlier revisions that are
draining. An authentication mismatch pauses the Root with `Unauthorized`.
A protection refusal pauses it with `TrustChanged`.

## Configuration and durable identity

Saved V1 HDFS Connections show **Update required**. Use **Update to HDFS V2**
to confirm the NameNode and choose authentication. The explicit save retains
the Connection ID, Mount IDs and literal paths. It creates a new Revision
with an anonymous Binding for SIMPLE or a fresh Vault Binding for Kerberos.
SIMPLE access edits create a new Revision and presentation-only renames keep
their Revision. Each Kerberos replacement creates both identities anew.

The settings document uses schema 9 while any HDFS V2 Connection exists. An
older build that cannot read schema 9 preserves the document and reports
`localSettingsUnavailable` for local Jobs. Deleting the last V2 record writes
schema 8 on the next durable save. Portable V7 carries legacy records. An
export with an HDFS V2 record requires a newer portable version.
[Application Settings](APPLICATION_SETTINGS.md#local-document-and-storage)

## Connection scope

| Status | Scope |
| --- | --- |
| Implemented in the development selection | HDFS V2 SIMPLE or Kerberos with ordered NameNodes, Hadoop XML draft import, Connection and Path Checks, explicit directory browsing and Parquet file reads. Kerberos keytab import, replacement and revocation through the native Vault. Stock DataNode protection is observed on file reads. |
| Decided for later stages | S3, SFTP and FTPS keep their saved records pending their own Driver stages. |
| Outside the supported scope | WebHDFS and gateways, ViewFS, write access and implicit endpoint discovery. |

The paired stock Hadoop 3.5.0 HA run verified XML import, saved values, and
both Checks before and after switching the Active NameNode and losing a
DataNode. Each run-sheet binds its result to the tested source.
[Native HA Gate 3](LOCAL_ACCEPTANCE.md#stock-ha-hdfs-native-gate-3) ·
[Native run-sheet](LOCAL_ACCEPTANCE.md#stock-simple-hdfs-native-acceptance) ·
[Keytab run-sheet](LOCAL_ACCEPTANCE.md#native-hdfs-keytab-import) ·
[Kerberos metadata acceptance](LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-metadata-acceptance) ·
[Kerberos file acceptance](LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-native-file-acceptance) ·
[HA nameservice smoke](LOCAL_ACCEPTANCE.md#native-hdfs-nameservice-smoke) ·
[Restart plan](research/remote-storage-restart-plan-20261119.md) ·
[Historical Connections guide](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/docs/HDFS_CONNECTIONS.md)
