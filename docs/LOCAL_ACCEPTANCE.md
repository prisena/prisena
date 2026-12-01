# Local Acceptance

> The default product uses the macOS filesystem. The stock SIMPLE run-sheet
> below uses the opt-in remote development selection. Earlier remote protocol
> sections retain their original evidence and build selections.

> **WP-L implementation, 2026-11-05:** Local/S3 now use Storage Browser
> exclusively. Legacy-mode instructions and comparisons below describe their
> original source cohorts; `=0` no longer selects an old Explorer. The
> [historical harness record](research/storage-browser-legacy-harness-retirement-20261105.md)
> preserves the dual-path source/ref and reproduction commands. Optional
> protocols still require exact `=1` without the old LEGACY marker. This edit
> performs no new native acceptance. The owner's Sleep/Wake check exception
> remains unrun and unpassed; do not request it again for this task.
> The [sole-path verification](research/storage-browser-sole-path-verification-20261105.md)
> records final automated checks and exact-source Local/S3/protocol-entry native
> observations. Earlier acceptance retains its own source and scope.


Last scoped update: 2026-10-27 (finite local Paimon Preview/Query and lifecycle accepted at4719);
earlier records retain their own source/evidence dates. Acceptance binds to a Git
commit, not a receipt
([ADR-0155](decisions/0155-simplify-to-one-format-generic-plugin-path.md)
removed the receipt/package admission system on 2026-09-26). Editing this page
does not perform another acceptance run.

The default and only product is local macOS Parquet inspection, read-only SQL
and Parquet test-data generation. The development `csv` plugin requires the
explicit `build-configs/csv-development.json` selection. The current
contracts are the [plugin guide](PLUGINS.md) (composition, frontend
availability, native authority/lifetime and startup) and the
[credential vault](CREDENTIAL_VAULT.md).

## Finder Parquet Open

Build the default selection with `bun run app:build` and use the resulting
`Prisena.app` for this check. Verify the actual bundle, using its path from
the build output.

```sh
app=target/release/bundle/macos/Prisena.app
plutil -lint "$app/Contents/Info.plist"
plutil -extract CFBundleDocumentTypes xml1 -o - "$app/Contents/Info.plist"
```

Confirm one `Viewer` with rank `Alternate` and `CFBundleTypeExtensions`
containing `parquet` and `pq`. Keep an existing competing default in place
for the first run. Use a disposable macOS account or VM for changing defaults.

1. Copy `test-data/prisena-demo.parquet` into a disposable directory with
   both extensions. Give one copy a filename with spaces, Unicode, a `%`
   and a `#`. Also create a malformed `.parquet` file and a directory with a
   `.parquet` suffix.
2. Quit Prisena. In Finder, Control-click the `.parquet` file and choose
   **Open With → Prisena**. Verify one File Tab with 6,000 rows and 12 Row
   Groups and confirm the existing default opener stays selected in Finder.
   Repeat while Prisena is already running with the `.pq` copy.
3. Open multiple valid files together. Check that their results each arrive
   once. Try a valid file and the malformed file together and verify that
   the valid file opens and an error reports the malformed one. An explicit
   `open -a "$app" <path>` for the directory must never start inspection.
4. Repeat with two Workspace Windows, an Editor Window and all Workspace
   Windows closed. Check that each destination has a live Workbench and that
   no Finder Open changes its Explorer Root. Repeat the same file and with
   an Open already active. Check the original work finishes or can be
   canceled and the next Finder item still runs.
5. In the disposable account, use **Get Info → Open with → Prisena → Change
   All**. Apply it to each extension if Finder uses separate types. Double-click
   both extensions. Repeat after quitting Prisena
   and confirm both resolve to Prisena with the expected File Tab.

Record the commit, build selection, macOS version and observations for the
actual bundle. The plist and Browser Mock checks alone provide no evidence
of Finder delivery or default association.

## Credential Vault development smoke

Use the macOS `loopback-development.json` selection with a unique app
identifier and disposable credentials. Open **Connections → Credential
protection**. Check that setup uses an owner-Window AppKit sheet and that
canceling it keeps the original Vault status. Exercise master-password setup,
lock, restart and unlock. A wrong password keeps the Vault locked and retains
the existing encrypted database. Check the weak-protection warning before
selecting the public default key, and check the cleanup state when changing
protection or archiving the old vault. Verify a new SIMPLE HDFS Check is
refused while locked and works after unlocking. Local Parquet inspection can
run with a locked Vault. Quit the isolated test app and remove
its disposable profile.
[Credential Vault](CREDENTIAL_VAULT.md) ·
[Build selection](BUILD.md#selection)

The 2026-11-21 macOS 27.0.1 ARM64 run used `1f6ff0032` with
`build-configs/loopback-development.json` and the paired Worker build identity
`e84406e8bde238b8`. The AppKit setup sheet showed two secure fields and a
separate confirmation with the weak-protection warning. Canceling left the
Vault uninitialized. A disposable master-password Vault was then seeded
through the restored native storage crate.

The native app reopened locked. It rejected an incorrect password and
accepted the existing test password. Two Workbench Windows displayed the
same unlock and lock transitions. A real stock SIMPLE NameNode Check was
refused while locked and succeeded after unlock. The local Parquet oracle
opened while locked and showed 6,000 rows in 12 Row Groups. Quitting while
unlocked and starting again restored the locked state and refused a new HDFS
Check. The isolated profile contained no plaintext fixture secret, and the
test App and Hadoop fixture exited normally. Browser Mock showed the
read-only controls in system, light and dark appearance. The storage tests
cover initialization, protection changes, reset and failed publication.

## Native S3 Connections and Explorer

Build the paired macOS app with `build-configs/loopback-development.json`
and a disposable profile. Start the owned [S3 fixture](../spikes/storage-browser-s3-fixture/README.md).
Save a custom S3 Connection with the fixture's loopback origin, path-style
addressing, HTTP and synthetic credentials. Save an `owner/oracle` mount and
open it in Explorer. Its HTTP cleartext warning stays visible. Connect while
the Vault is locked, unlock it in Connections and refresh the same Root.
Replace the saved credential and reconnect. Open a second mount at the
bucket root and expand `names/`.

The initial 2026-11-23 smoke used the Host-only build of the executable
source at `a9f2fecd7`. Computer Use verified native sheet cancellation and save,
credential-unavailable status and zero requests while locked, explicit
Reconnect after a new Binding and Revision, and unchanged Connection and
Mount identities. Explorer showed the fixed Parquet object and preserved
spaces, literal plus and percent escapes in the expanded prefix. The fixture
recorded five signed LISTs during those operations, with the synthetic
session token present before replacement and absent afterwards. Both
Settings mirrors agreed.

The paired bundle from `93f6031d1` reopened those saved settings, unlocked
the same disposable Vault and showed `prisena-demo.parquet` with the HTTP
cleartext warning. That reconnection issued one signed ListObjectsV2
request. The browsing runs issued zero object HEAD or GET requests.
[PR #1240](https://github.com/prisena/prisena/pull/1240)

## Native S3 Parquet through Host range reads

Use the paired development build and the owned S3 fixture above. Compare the
local `test-data/prisena-demo.parquet` with `s3://owner/oracle/prisena-demo.parquet`.
Connect the mount and verify the first file request follows the explicit Open.
Read Preview, then open Row Group #0, `trip_id`, Page #1 and its stored Bytes.
Run the same four-value SQL aggregate used for the stock HDFS check.
[SQL query](#stock-ha-hdfs-native-gate-3)

Use the fixture's targeted object faults to hold a conditional GET for
cancellation. For the rewrite case, start the
fixture with `--allow-oracle-rewrite`, rewrite the in-memory object during a
held conditional GET and release the response. In the disposable profile,
import its own exported settings while a development hold Query is running.
The import creates a fresh Connection identity and revokes the original one.
[Fixture controls](../spikes/storage-browser-s3-fixture/README.md#control)

On 2026-11-23, Computer Use compared local and anonymous S3 on a paired debug
build from `89869fb0f04c12800fc27e6b2f6990f8245548ce`. Both showed 6,000 rows,
12 Row Groups and the same Preview range and first four `trip_id` values. The
same Data Page V2 covered rows 0–127 with a 26 B header and 114 B payload. The
first 16 stored bytes matched, and both had `07 21` at offset `0x001A`. SQL
returned `6,000`, `10,000,000`, `10,005,999` and `60,017,997,000` on both.
Explorer issued only LIST before Open. Every subsequent object GET carried
`Range` and `If-Match` for the fixed oracle.

Canceling the Run at held GET 231 settled it without rows. `lsof` showed the
Host's fixture TCP socket close while the server still held the response. The
Worker showed Unix sockets and zero TCP or UDP sockets during the hold. The
rewrite changed the validator and produced HTTP 412 at GET 424. The Run showed
the source-change failure and no rows, and its captured Overview remained
available. An access edit under the same Binding left an already-held Run active.

The paired build from `8326cacedd211a147f99db36d204a3c5e76d1ce1` repeated
S3 Open, Preview and the aggregate. Importing its own exported Connections
while a Query held caused the active Run to fail as revoked. That build used
`loopback-development.json` on macOS 27.0.1 (26A434) arm64. Its Host and Worker
SHA-256 were
`2d2c4a321791437f7fdc2e53973cd7201cb650f0b5393798990d9872eba383b2` and
`c33f7a6fb9aa661d4e347769bf10eb9e2f6296c5287eeec72f94637c1164cb58`.
[PR #1241](https://github.com/prisena/prisena/pull/1241) ·
[S3 throughput qualification](research/s3-query-throughput-20261123.md)

## Stock SIMPLE HDFS native acceptance

The repository owner runs this first paired macOS acceptance with the stock
Hadoop 3.5.0 SIMPLE fixture on Apple Silicon. Run the commands from the
repository root in a clean checkout of the commit you intend to test, with
Docker Desktop running, the pinned image available and the native development
prerequisites installed.
[Fixture image and provenance](../spikes/hdfs-app-acceptance/README.md#pinned-runtime) ·
[Native build prerequisites](BUILD.md)

### Prepare the fixture and paired app

```sh
git rev-parse HEAD
git status --short
sw_vers
docker version --format '{{.Server.Version}}'
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py up --profile simple
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify
```

Verify reports `simple` authentication, Hadoop 3.5.0 and the Parquet oracle
digest. It also reports the NameNode and DataNode ports. The defaults are
`127.0.0.1:18020` and `127.0.0.1:19866`, respectively.

Start the native app in another terminal. The unique identifier gives the
run its own Application Support settings and Workbench state. Keep the
printed identifier for cleanup.

```sh
acceptance_id="app.prisena.hdfs-simple-$(uuidgen | tr '[:upper:]' '[:lower:]')"
printf '%s\n' "$acceptance_id"
PRISENA_BUILD_CONFIG=build-configs/loopback-development.json \
  ./run-dev.sh --config "{\"identifier\":\"$acceptance_id\"}"
```

### Check, browse and compare

1. In **Connections**, add an HDFS Connection with SIMPLE user `reader`,
   the verified NameNode host and port, **Follow cluster** and DataNode
   address mode **IP address**. Use **Check Connection**. Expect SIMPLE,
   **No protection**, **Unencrypted link** and **Unobserved** for the
   DataNode.
2. Add the literal mounted path `/browse`. **Check Path** should confirm
   directory access. Use **Open in This Window**, then **Connect**. Expand
   `dir-01`, its `nested` child and `mixed`. Refresh the Root and expand
   `denied` to see a permission refusal.
3. Open `dir-01/nested/events.parquet`. The Open shows 6,000 rows in 12 Row
   Groups and an `hdfs://` source with the observed SIMPLE authentication
   and unprotected NameNode and DataNode links. Use **Open As → Parquet
   file** on `dir-01/nested/extensionless` and compare the Open results.
4. Use **Read into Preview** on the remote file. The first 50 rows begin at
   trip ID 10,000,000. Open a Page's detail on request and view its stored
   Bytes. Open `test-data/prisena-demo.parquet` with the native file picker
   and compare the Preview and the same Page's detail and stored bytes.
5. Run this read-only SQL in each file's Query page.

   ```sql
   SELECT count(*) AS row_count, min(trip_id) AS min_trip_id,
          max(trip_id) AS max_trip_id, sum(trip_id) AS trip_id_sum
   FROM data;
   ```

   Both runs should return 6,000, 10,000,000, 10,005,999 and 60,017,997,000.

### Check source changes and cancellation

1. Open `/browse/mutable.parquet`, read a Page's stored bytes and leave that
   Session open. In the fixture terminal, replace the HDFS file with the
   same Parquet bytes.

   ```sh
   python3 -I -B spikes/hdfs-app-acceptance/acceptance.py mutate rewrite
   ```

   Run a new Query in the old Session and expect a source-change refusal.
   The already-read Page bytes stay available. Use **Open Latest** and
   verify that a new Session and HDFS Revision open and the aggregate
   succeeds again.
2. On the latest Session, run `/* prisena-test:hold */ SELECT trip_id FROM data`.
   Use **Cancel query** while the Run is active. Expect a canceled Run without
   Results, then repeat the aggregate to verify that a fresh Job can read the
   file. The automated stock suite measures socket closure during a held block
   read.
   [Automated stock checks](#automated-stock-simple-hdfs-fixture)

### Clean up and record the result

Remove the test Connection in the isolated profile, quit the app and stop
the dev launcher. The temporary settings folder is under
`~/Library/Application Support/` with the identifier printed at startup.
Remove that run's folder if keeping it is unnecessary. Stop the fixture even
if an earlier step failed.

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py down
docker container ls --all --filter label=prisena.hdfs.acceptance=simple
docker volume ls --filter label=prisena.hdfs.acceptance=simple
```

Expect container exit 0 and empty fixture inventories. The owner records the
tested Git commit, build selection and results for Checks, Browse, Parquet
parity, rewrite/reopen, cancellation and cleanup in the issue. Report any
failed or skipped step. The gate requires the paired native app. Later
commits trigger a repeat of this gate only when they change a protocol client
or the Range Channel.
[Owner acceptance issue](https://github.com/prisena/prisena/issues/1091)

### Stock SIMPLE result on 2026-11-21

The owner delegated this native run to Codex using Computer Use. It used
the paired Apple Silicon debug app and Worker built from `a9b095eab` with
`build-configs/loopback-development.json`, build identity `9c91e4ac001ff1c8`
and Worker protocol v4. The stock Hadoop 3.5.0 fixture ran on macOS 27.0.1
with Docker Engine 29.3.1. Both Checks, nested and mixed-name browsing,
refresh, permission refusal, Open and extensionless Open As passed.

The HDFS and local Preview windows matched in the displayed rows. Page #1
of Row Group #0's `trip_id` showed `RLE_DICTIONARY`, with a 26-byte header
and a 114-byte stored payload. All 140 bytes matched. Both aggregate SQL
results were 6,000, 10,000,000, 10,005,999 and 60,017,997,000. A same-content
rewrite fenced new reads on the old Session and preserved those bytes.
Open Latest admitted a new Revision. Canceling a held SQL Run kept no
Results. A new aggregate on that Revision succeeded. The test Connection,
isolated app profile and fixture were cleaned up, and the container exited
with status 0.
[Recorded native acceptance](https://github.com/prisena/prisena/issues/1091#issuecomment-7059009485)

## Connections and HDFS V2 settings

Run the [remote development selection](BUILD.md) on macOS. Use a dedicated
app identifier for the smoke run so the test writes to its own settings
directory. In **Connections**, create a SIMPLE HDFS Connection with one
NameNode. Add a mounted path, then edit the NameNode and path. Quit and reopen
the app. Verify the edited values, remove the mounted path and delete the
Connection. Both settings mirrors use schema 9 while the Connection exists
and schema 8 after deletion. The V7 export control explains the version limit
while a V2 record is saved.

The isolated WKWebView run on 2026-11-20 used `b991a40d1`. A process restart
preserved the edited NameNode port and literal path `/stage/%20/latest`.
The two native mirrors matched at schema 9 and returned to schema 8 after
deletion. The Browser Mock exercised the sidebar in Light and Dark at
400×270, including the V1 upgrade and mounted-path editor.
[HDFS Connections](HDFS_CONNECTIONS.md)

## Native HDFS keytab import

Use the remote development selection with a dedicated app identifier and two
disposable keytabs for the same explicit principal. Keep a keytab for a different
principal to check rejection. In **Connections**, create a single-NameNode HDFS
V2 Connection with **Kerberos**, a realm, both principals and ordered KDC
endpoints. Cancel Vault setup, native principal confirmation and the file
picker in separate attempts. Each cancel leaves the Connection unchanged.
Choose the wrong-principal file and verify refusal. Save with the matching
file and reopen the edit form to inspect the settings.

Replace the keytab and verify both Settings mirrors store a new Revision and
Binding. Lock the master-password Vault, delete the Connection and verify
another Window shows pending cleanup. Start a fresh import while locked.
Unlock from that form, complete the save, and verify that the warning clears
in both Windows after the new Connection commits. Quit the isolated app and
remove the disposable profile.

The 2026-11-22 run used `9589da419` on macOS 27.0.1 arm64 with
`loopback-development.json` and Worker identity `e84406e8bde238b8`.
An incomplete client principal was rejected before Vault setup. Canceling
setup, principal confirmation or the file picker kept the original draft.
The picker rejected a different client's keytab. Import with AES enctype 17
and replacement with enctype 19 succeeded. Both mirrors kept the Connection
ID and ordered KDC endpoints while recording the new Revision, Binding and
NameNode port. Locked revocation removed the old Connection and showed
pending cleanup in two Windows. A fresh import unlocked the Vault,
committed at its original revision and cleared the pending status in both
Windows. The two mirrors matched at document revisions 1, 3, 4 and 6.
System, light and dark appearance and keyboard access at 400×270 were
checked in the app. [Acceptance PR](https://github.com/prisena/prisena/pull/1177)
[HDFS Connections](HDFS_CONNECTIONS.md) · [Credential Vault](CREDENTIAL_VAULT.md#hdfs-keytabs)

## Stock Kerberos HDFS metadata acceptance

Use the remote development selection, an isolated app profile and a stock
Kerberos NameNode. Import the disposable client keytab and add `/browse` as a
mounted path. Connect in Explorer before running Connection Check. Expand the
test directories and compare the KDC and NameNode aggregate counters.

Temporarily deny ticket issuance to the disposable client. Run **Check
Connection** and refresh that same Explorer Root. Re-enable issuance and
refresh once more before Check. A successful explicit Check should then let
the same Root refresh. Compare the Connection and Path Check details. Lock
the Vault, confirm that a fresh Path Check is refused, and retry after unlock.

The 2026-11-22 Computer Use run used `4589ed37b` on macOS 27.0.1 arm64 with
`loopback-development.json` and Worker identity `e84406e8bde238b8`. The stock
Hadoop 3.5.0 privacy fixture listed 20 distinct child directories. The KDC
issued one TGT and one service ticket for those expansions. After the test
KDC rejected the client, the existing Root retained its rows. Refresh after
restoring the client made zero KDC exchanges until an explicit Check recovered
the same Binding. Connection and Path Check showed the exact NameNode service,
enctype 20, privacy and an unobserved DataNode. The locked Path Check refused
and unlock allowed a new ticket group. The app exited and its profile,
keytabs and fixture container were removed.
[Acceptance PR](https://github.com/prisena/prisena/pull/1182) ·
[HDFS Connections](HDFS_CONNECTIONS.md)

### Managed Kerberos fixture matrix

```sh
for protection in authentication integrity privacy; do
  for enctype in 18 20; do
    python3 -I -B spikes/hdfs-app-acceptance/acceptance.py \
      run --profile kerberos --protection "$protection" --enctype "$enctype"
  done
done
```

The 2026-11-22 automated run at `c04df1203` used Hadoop 3.5.0 and the
isolated MIT KDC from the pinned ARM64 fixture image. The Core test used
`hdfs-kerberos` with an in-memory fixture keytab source. All six combinations
passed Connection Check, Path Check and the 20 distinct Explorer expansions.
Each run read one credential and acquired one TGT and service ticket before
lock. An admitted operation finished with its original loan while the Vault
was locked, and a new Path Check was refused. After unlock the KDC counters
showed two TGTs and two service tickets in total. The NameNode audit counted
20 distinct child directories in every run.

The tests inspected Settings mirrors, Browser payloads and captured application
stdout and stderr for the known fixture key material. The private runtime
directory held only the original keytab input. Runtime tickets stay in the
Host's opaque, in-memory ticket owner. Each run removed the fixture container
and copied input. The paired AppKit and SQLCipher acceptance above used
privacy and AES20. [Managed fixture](../spikes/hdfs-app-acceptance/README.md) ·
[Matrix PR](https://github.com/prisena/prisena/pull/1186)

## Stock Kerberos HDFS native file acceptance

Use the paired remote development selection and a dedicated app identifier.
The fixture uses stock Hadoop 3.5.0, NameNode privacy with AES20 and the
DataNode transfer-key mode with AES/CTR.
[Pinned fixture](../spikes/hdfs-app-acceptance/README.md#stock-secure-datanode-fixture)

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py \
  up --profile kerberos-data --data-protection key-aes
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py verify --profile kerberos-data
test_keytab_dir=$(mktemp -d /private/tmp/prisena-key-aes.XXXXXX)
(umask 077
 docker exec prisena-hdfs-kerberos-data-acceptance /bin/cat /state/client.keytab \
   > "$test_keytab_dir/client.keytab")
acceptance_id="app.prisena.hdfs-key-aes-$(uuidgen | tr '[:upper:]' '[:lower:]')"
PRISENA_BUILD_CONFIG=build-configs/loopback-development.json \
  ./run-dev.sh --config "{\"identifier\":\"$acceptance_id\"}"
```

1. Create a Kerberos HDFS Connection in the isolated profile. Use
   `PRISENA.TEST`, `client@PRISENA.TEST`, the fixture NameNode and KDC
   ports, `hdfs/namenode.prisena.test@PRISENA.TEST`, **Hostname** for
   the DataNode address and **Require privacy**. Import the temporary keytab
   through the native Vault flow.
2. Run **Check Connection** and **Check Path** for `/browse`. Both show the
   observed NameNode privacy, service and enctype 20. The DataNode is
   **Unobserved** on these calls. Open the Root in Explorer and connect.
3. Open `oracle.parquet`. The Session shows Kerberos, NameNode privacy,
   DataNode privacy and **AES/CTR**. Compare Open and Preview with the local
   oracle. Run the aggregate from the SIMPLE native run-sheet against both.
4. Open `mutable.parquet` and replace it with the fixture's identical
   Parquet contents using `acceptance.py mutate rewrite --profile kerberos-data`.
   The old Session's next live read reports a source change. **Open Latest**
   reads the fresh Revision.
5. Cancel a held SQL Run on the current protected Session. Verify its
   canceled state and run the aggregate in a new Job.
6. Use **Require integrity** on a separate test Connection to the same
   fixture. NameNode Check and Path Check succeed. Opening the file refuses
   the DataNode transfer and reports the observed AES/CTR mode.

Remove the test Connections, quit the isolated app and stop the fixture with
`acceptance.py down --profile kerberos-data`. Remove the owned profile and
private keytab directory. Record the app commit, selection, paired Worker,
fixture configuration and observed native results.
[#1194](https://github.com/prisena/prisena/issues/1194)

### Stock Kerberos file result on 2026-11-22

The owner delegated Gate 2 to Codex using Computer Use. The paired debug app
and Worker were built from `d60e10585257e5987fba632a62348b5d62269872` with
`build-configs/loopback-development.json` on macOS 27.0.1 arm64. The Worker
reported build identity `3f3b87f09d2bb980` and protocol v4. The app executable's
SHA-256 was `8d5210ae9d45a3d51a4669e6fe2c6d4fc27a62d476c70831d595e31d2d7675f7`
and the bundled Worker's was
`7a81ffcb33a19a1581adff9f1f9f38c852843aef0e40a074983887b2e5f39b23`.
The pinned stock Hadoop 3.5.0 fixture used Docker Engine 29.3.1, NameNode
privacy with enctype 20 and the DataNode AES/CTR transfer-key profile.

Keytab import, Connection Check, Path Check and Explorer browsing passed.
Both Checks showed the saved service principal, NameNode Privacy and DataNode
Unobserved. The opened file's Revision showed Kerberos, Privacy for both
links and AES-CTR. Both the remote and local oracle had 6,000 rows and 12 Row
Groups. All 18 visible Preview rows matched. The aggregate returned 6,000,
10,000,000, 10,005,999 and 60,017,997,000 in both places. The oracle SHA-256
was `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.

After an identical-content rewrite, the old `mutable.parquet` Session
refused SQL because the source changed. **Open Latest** admitted a different
Revision. Canceling a held SQL Run on that Session left no Results, and a new
aggregate on it succeeded. With **Require integrity** on a separate
Connection, both Checks still passed and showed the DataNode as Unobserved.
Explorer Open refused the file. Its keyboard-accessible Failure details
reported the observed NameNode privacy and DataNode privacy with AES/CTR.
The isolated app exited and its profile, caches, keytab and fixture were
removed after the run.

## Native HDFS nameservice smoke

Run the [stock HA fixture](../spikes/hdfs-app-acceptance/README.md#stock-ha-and-replica-fixture)
with the paired remote development selection and a dedicated app identifier.
Save both configured NameNodes in order with SIMPLE user `reader` and
**Hostname** for the DataNodes. Mount `/browse`, run both Checks, and open
`oracle.parquet` in Explorer. Record its file witness and NameNode in Revision.
Switch Active in the fixture while the Root is open. Refresh the Root, use
**Open Latest**, and compare the file witness, responding NameNode and SQL.
Run both Checks with the new Active. Close the test app and remove its
isolated profile and fixture.

Computer Use verified the SIMPLE HA flow on 2026-11-22 at
`f996420c8a2b234ef8efd46a27642e3ed99b172b` on macOS 27.0.1 arm64. The stock
Hadoop 3.5.0 fixture used NameNode ports 18120 and 18121 and DataNode ports
19966 through 19968. The pair used `loopback-development.json` and Worker
identity `3f3b87f09d2bb980`, protocol v4. The app executable SHA-256 was
`7f5f4a805886f6bc899d5eda8ed40ba940e042af09a3357041f30aee1ba298ef`
and the paired Worker's was
`0ce7d9688a2f059e6c265f4578f1401da5479449a5df4377b56d0247d421b689`.

The native form stored both endpoints in order. Both Checks showed
`127.0.0.1:18120` while `nn1` was Active. Open showed 6,000 rows, 12 Row
Groups and the same endpoint as **File witness NameNode**. After switching
Active to `nn2`, the existing Root refreshed and **Open Latest** retained the
original Revision with `127.0.0.1:18121` as its witness NameNode. SQL returned
6,000, 10,000,000, 10,005,999 and 60,017,997,000. Both subsequent Checks showed
the second NameNode and DataNode Unobserved. The isolated app exited and its
profile and the fixture were removed.

### Native Kerberos Connection result on 2026-11-23

The paired debug app from `c5960522f2ad535719fd00b4f18eeec097423224` ran on
macOS 27.0.1 arm64 with `loopback-development.json`, Worker identity
`3f3b87f09d2bb980` and protocol v4. The app executable SHA-256 was
`59f8e1aea28c65f81483ed4ceba6048b6b09df0730e3787c2410da8a70ba5057` and the
bundled Worker's was
`a0b972bbf01c2b00d94ac9ff78cb865e640afd7b8b2a82ff2ee9f9853e776d98`.

Computer Use imported the disposable test keytab and saved two explicit
NameNode endpoints with distinct service principals. The corrected save
receipt opened the Connection details with both original entries in order.
The first loopback port was closed. Connection and Path Check used the stock
NameNode at `127.0.0.1:18320` and reported Privacy, enctype 20 and DataNode
Unobserved. The Explorer opened the 6,000-row Parquet oracle through the same
checked Session. Revision showed the second NameNode as witness issuer and
DataNode Privacy with AES-CTR. SQL returned the four oracle aggregates above.
Across the complete workflow, the fixture KDC recorded one AS issuance and
two TGS issuances. The app, isolated profile, keytab copy and fixture were
cleaned up.

## Stock HA HDFS native Gate 3

Use the paired `loopback-development.json` build with a dedicated app
identifier and the [stock HA fixture](../spikes/hdfs-app-acceptance/README.md#stock-ha-and-replica-fixture).
Start the fixture with all three DataNodes live. Copy its generated
`core-site.xml` and `hdfs-site.xml` from `/state/conf` inside the owned
container to a temporary macOS directory. Select those local files in the
native **Import Hadoop XML** form.

1. Open the tracked local Parquet oracle and record Open, Preview and the
   four-value aggregate below.
2. Review the imported nameservice, ordered NameNodes, authentication,
   minimum protection and address mode. Enter the fixture's SIMPLE user
   `reader`, save, and mount `/browse`. Run both Checks, connect in
   Explorer, and compare the remote file's Open, Preview and SQL.
3. With the Root still open, use the fixture's `failover` control. Refresh
   the Root and confirm the responding NameNode with Connection Check.
4. Stop an owned DataNode with `stop-datanode`. Run both Checks, refresh and
   expand the same Root, and use **Open Latest** on the observed file.
   Check the new Tab's Revision and File witness NameNode. Repeat Preview
   and SQL. Use the stock client to check the surviving replicas and the
   read-back digest, then close the isolated app and remove the fixture.

```sql
SELECT count(*) AS row_count, min(trip_id) AS first_trip,
       max(trip_id) AS last_trip, sum(trip_id) AS trip_id_sum
FROM data
```

### Gate 3 result on 2026-11-23

Computer Use ran the paired debug build from
`5e8126cb498bfb4e3072bdde698ba12eb6a6bb37` on macOS 27.0.1 (26A434) arm64.
The Host SHA-256 was
`a71704ddcf52957dd4d82dcf6304bd0278fb408024414b09077ae858f3003278`.
The Worker used `loopback-development.json`, build `3f3b87f09d2bb980` and
protocol v4. Its SHA-256 was
`cb1c41561c88dac996dcd5df9bd79b5071ea39ba2d59020dc9710f205479e3ac`.
The fixture ran the pinned stock Hadoop 3.5.0 ARM64 image
`sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`.
Two NameNodes used three JournalNodes through QJM. Three DataNodes published
transfer ports 20666–20668 on host loopback.

The imported `prisena-ha` draft showed `127.0.0.1:18620` then
`127.0.0.1:18621`, SIMPLE, Follow cluster and Hostname. The saved settings
matched those values, with user `reader` and mount `/browse`. Both initial
Checks responded from `18620`. The first remote tab showed Revision
`hdfs-5fb30485b813fc2f1dda4f7e` with `127.0.0.1:18620` as its File witness
NameNode.

Active switched from `nn1` to `nn2`. The original Root refreshed and
Connection Check showed `18621`. After stopping `dn1` at `20666`, both
Checks showed `18621` with no NameNode protection and DataNode Unobserved.
The same Root refreshed and opened `dir-01/nested`. **Open Latest** opened
a new File Tab with the same Revision and File witness NameNode
`127.0.0.1:18621`.

Local, initial remote and post-loss Open each showed 6,000 rows and 12 Row
Groups. Preview showed the first four trip IDs 10,000,000 through
10,000,003 in all three runs and rows 0–49 after the replica loss.
SQL returned 6,000, 10,000,000, 10,005,999 and 60,017,997,000 each time.
The stock client verified six blocks at two replicas each, down from three
per block, and read SHA-256
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`,
also measured from the local fixture.
[#1221](https://github.com/prisena/prisena/issues/1221)

## SIMPLE HDFS directory browsing and Checks

On macOS, run the remote development selection under a dedicated app
identifier. Start `python3 scripts/fixtures/hdfs-simple-namenode.py` and use its
printed port with `127.0.0.1` and the SIMPLE user `reader`. Add `/browse` and
`/browse/hold` as mounted paths. Check Connection, check `/browse`, then open it
in Explorer with **Connect**. Expand `dir-01/nested`, refresh the Root, and
expand `denied` to see the permission refusal. Check `/browse/hold` and cancel
while its response is held. With `/browse` showing rows, edit the Connection to
**Require privacy**. Explorer retains the existing rows while waiting to
reconnect. Reconnect shows the protection refusal. Connection Check displays
the observed SIMPLE authentication and unencrypted NameNode link. Path Check
refuses before contact.

The isolated WKWebView run on 2026-11-20 at `aee209dd1` exercised the two
Checks, multilevel browsing, refresh and permission refusal. The follow-up
at `004151d385` exercised the typed privacy refusals, Path Check cancellation
and the retained Root projection through the privacy edit. One initial rebind
run showed stale Explorer status. The later trace and a repeat on the
uninstrumented pair both observed explicit rebind and retained rows.
The Browser Mock exercised both Check results by keyboard at 400×270 in
Light and Dark appearance. These runs use the scripted local NameNode.
The [stock Hadoop fixture](#automated-stock-simple-hdfs-fixture) also
exercises the native Browser and Storage Access interfaces in Rust.

The application fixture verifies one socket across 20 sequential directory
expansions, old-call drain through a Revision change, transport retry,
cancellation and directory replacement.

```sh
cargo test --locked -p prisena-core --features hdfs \
  hdfs_browser_reuses_sessions -- --ignored
```

## SIMPLE HDFS Parquet reads

Make a disposable copy of `test-data/prisena-demo.parquet` and pass it to
`scripts/fixtures/hdfs-simple-namenode.py --parquet`. Run the remote development
selection under an isolated macOS app identifier. Mount `/browse/dir-01/nested`
and connect. Open `events.parquet`, then use **Open As → Parquet file** on
`extensionless`. Both paths refer to the fixture. Check Preview, a Page's
explicit detail and stored bytes, and a read-only Query. Repeat Open, Preview
and Query with the same local file.

The 2026-11-20 WKWebView run at `68cbc9930` used the paired Parquet Worker.
Both Open results showed 6,000 rows and 12 Row Groups. Preview began at trip
ID 10,000,000. An aggregate over `data` returned 6,000 rows, trip IDs
10,000,000 through 10,005,999, and a sum of 60,017,997,000 remotely and locally.
The HDFS Session showed its `hdfs://` path, SIMPLE and no protection on both
observed links. Page detail returned `RLE_DICTIONARY` and the Bytes view
showed the 24-byte header and 20-byte stored payload.

A same-byte replacement changed the file's witness. The old Session refused
a new Query and continued displaying already-read Page bytes. **Open Latest**
opened a new Session with a new HDFS Revision. A second fixture with
`--read-delay 70` held an actual `OP_READ_BLOCK`. Cancel Open and the request
timeout each ended the DataNode connection. During a held read the TCP socket
belonged to the Host and the paired Worker had no INET descriptors. The range
supply carries no credentials. These are scoped scripted SIMPLE observations.
The [stock Hadoop fixture](#automated-stock-simple-hdfs-fixture) runs the
corresponding integration tests on Hadoop 3.5.0.

The follow-up at `90f87dd4b` opened the current file after replacing it
between listing and Open. The paired build at `11c1fd5c0` opened
` padded.parquet ` through Open As and displayed both spaces in its encoded
URI.

The ignored Browser-to-Storage Access regression also compares all fixture
bytes and observes complete witness changes after append, same-length rewrite
and deletion.

```sh
cargo test --locked -p prisena-core --features hdfs \
  hdfs_open_binds_the_browser_file -- --ignored
```

## Automated stock SIMPLE HDFS fixture

On Apple Silicon with Docker Desktop running and the pinned image cached,
run the fixture's setup, verification, tests and cleanup together.

```sh
python3 -I -B spikes/hdfs-app-acceptance/acceptance.py run --profile simple
```

The fixture publishes its stock Hadoop 3.5.0 NameNode and DataNode on
`127.0.0.1` and seeds a six-block copy of the tracked Parquet oracle. The
ignored tests cover cross-block reads, Connection and Path Check, nested
directory browsing, mixed-name pagination and permission refusal. Twenty
directory expansions use one observed NameNode TCP connection. Loopback
forwarders hold stock replies to verify socket closure on Browse and block
read cancellation and on a block read deadline. The paired in-process Host
and Parquet Worker compare Open, Preview, Page detail, Page bytes and SQL
against the local oracle. Append, same-length rewrite and deletion exercise
the source witness, retained Page evidence and reopening the latest file.

The 2026-11-20 run at `edb6fbf45` used Docker Engine 29.3.1 on ARM64.
Fixture startup and oracle verification passed. Each of the three ignored
Rust cases passed. The container exited with status 0 and the final Docker
queries found no `simple` fixture containers or volumes.

The paired native App uses the same fixture and a separate owner run.
[Native run-sheet](#stock-simple-hdfs-native-acceptance) ·
[Stock fixture guide](../spikes/hdfs-app-acceptance/README.md)

## Loopback native development smoke

Build and run the paired selection on macOS.

```sh
PRISENA_BUILD_CONFIG=build-configs/loopback-development.json bun run dev
```

1. Use **File → Open Loopback Parquet…** to pick a disposable copy of
   `test-data/prisena-demo.parquet`. The selected file's parent is the
   loopback root. Check the `loopback:///` location and `loopback-`
   Revision in Properties.
2. Compare the Open format evidence, Preview rows, a Page's detail and
   stored Bytes, and the rows from a read-only Query with the same file
   opened through **File → Open File…**.
3. Submit `/* prisena-test:hold */ SELECT trip_id FROM data`, cancel the Run
   and check its canceled result. A fresh Preview of the same file can
   still read it.
4. Append a byte to the disposable copy. Submit a fresh Preview window
   or a Query and check the source-change refusal. A previously delivered
   view remains evidence of the original Revision.
5. The default selection's File menu offers its local commands. The
   [Worker sandbox profile](PLUGINS.md#remote-range-sources) has no
   network rule in either selection.

The 2026-11-20 run used an isolated real WKWebView from the native
implementation in `9f9446158`. It opened the loopback source, showed 50
of 6,000 Preview rows, opened Data Page V2 detail and Hex Bytes, and
returned 6,000 from a read-only aggregate. The held Query canceled with
no Results. A fresh Query on an altered disposable copy showed the
source-change refusal. The app exited normally.

The confined `spawned_worker_loopback_reads_cancels_and_refuses_source_drift`
test at `9ce9bd6b7` compared the descriptor and range results, canceled a
Query and refused the changed witness. That revision also verified that
the original Open refuses a replacement before its first observation.
[Reproduce the timing and Host resource baseline](research/loopback-parquet-range-baseline-20261120.md).

```sh
PRISENA_BUILD_CONFIG=build-configs/loopback-development.json bun run worker:build
PRISENA_SMOKE_WORKER="$PWD/target/debug/prisena-default-worker" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
  --features plugin-parquet,query,generate,query-test-controls,remote-sources,test-support \
  spawned_worker_loopback_reads_cancels_and_refuses_source_drift -- --ignored
```

## Workbench failure details and Worker log

In the repository root, build and run the paired Parquet development
selection. Use a disposable file distinct from the tracked demo fixture:

```sh
smoke_dir="$(mktemp -d "${TMPDIR:-/tmp}/prisena-failure-smoke.XXXXXX")"
printf 'PAR1' > "$smoke_dir/short-footer.parquet"
printf '%s\n' "$smoke_dir/short-footer.parquet"
PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev
```

1. Open that file and expand **Failure details**. Verify
   `parquetCaptureFailed (open)`, the Job, Failure origin and Developer
   Detail. Use **Copy failure details** and check those fields in the copied text.
2. Move the failed Tab into an Editor Window. Check the same Job and origin
   there. Select **Open Worker log** and check that the Epoch is the one
   that served the failed Open and the failure record is for the same Job.
3. Select **Export log…**, save to the temporary directory, and open the
   JSON. Verify `schemaVersion` is `prisena-worker-log-v1` and the Epoch and
   Job match the on-screen log.
4. Open the valid local demo and run `SELECT * FROM nonexistent`. Check the
   unknown-table alert, available tables and public diagnostic. Run
   `DELETE FROM data` and check the read-only alert and public diagnostic.
   Both failures keep `queryPlanningFailed (sql)` in **Failure details**.
5. Run `SELECT CAST(note AS BIGINT) FROM data` on that same local demo.
   Check the `queryExecutionFailed (datafusion)` Job for **Unclassified
   developer detail** in **Failure details** and the matching Worker Log
   record. **Copy failure details** and the explicitly exported log retain
   the classification. The default product selection with its paired
   Worker omits unclassified developer detail for the same Query.
6. In `parquet-development`, run
   `/* prisena-test:note */ SELECT COUNT(*) FROM data`. It returns 6,000.
   Open the latest Worker Log from **Format Workers** and check the
   **Development Note** with that Query's Job. Run
   `/* prisena-test:panic */ SELECT COUNT(*) FROM data` and open its log
   from the failed Run. Check that the **Worker panic** row shows the actual
   origin and labelled **Unclassified developer detail**. Export the same
   attempt and check its Job and Epoch and both development records.
7. Run `/* prisena-test:note-burst */ SELECT COUNT(*) FROM data` and check
   that it succeeds when the log reports a coverage gap. Quit the app and
   remove the disposable files.

The [diagnosability plan](DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#a5-the-workbench)
records the scoped A5 run and the separate Browser Mock presentation check.

## Delta development Worker memory ceiling

Delta is paused until `deltalake-core` supports DataFusion 56
([ADR-0301](decisions/0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md));
this workflow applies once the plugin is restored. Use the [Delta memory ceiling build](../plugins/paused/delta/build-configs/delta-memory-ceiling-development.json).
Open an ordinary finite local Delta fixture with readable data and open the
Parquet demo in another Window. Use two Windows showing the Delta source
to check epoch-wide Session loss. See the [table fixture exporter](../plugins/paused/delta/native/host_tests/README.md)
when a disposable Delta table is needed.

1. On Delta, run `/* prisena-test:memory-rust */ SELECT COUNT(*) FROM data`.
   Check `workerMemoryLimit (rust-requests)` in **Failure details**. Open
   the Worker Log from those details and verify the matching epoch shows
   one memory refusal and its observed exit.
2. In **Format Workers**, verify the 64 MiB Rust limit, the 96 MiB
   footprint trigger and their separately labelled peak readings. After
   cleanup, select **Retry Worker**. Check both prior Delta Sessions stay
   lost and reopening uses a new epoch. Parquet still serves Query.
3. Repeat with `/* prisena-test:memory-fallible */ SELECT COUNT(*) FROM data`.
   The test callback handles its allocation refusal and the epoch still
   fails. After Retry and reopen, run
   `/* prisena-test:memory-native */ SELECT COUNT(*) FROM data` and check
   the `physical-footprint` subject and Host termination. Verify Retry
   followed by an ordinary Delta Query succeeds in a new epoch.
4. Run `/* prisena-test:memory-soft */ SELECT COUNT(*) FROM data`. Check
   `operationMemoryLimit (rust-requests)` in **Failure details** and
   verify Format Workers still shows the same ready epoch. Run an ordinary
   Query from that Session and verify the 601-row result.

### Delta CDF memory pilot

Use the same named build with the
[101-member CDF export](../plugins/paused/delta/native/host_tests/README.md#delta-cdf-pilot-fixture).
Open it as a Delta Lake table and select **Change data feed**. Verify the
declared member window shows rows 0–99 of 101. Advance to row 100, then
return to the first window. The controls show the first and last bounds.
In a second Window, open the ordinary 601-row fixture and exercise Preview,
Query and the cooperative refusal above. Return to the CDF Window and
advance again while the Worker stays ready.
[Source and artifact record](TABLE_FORMAT_PLUGIN_PLAN.md#delta-cdf-worker-memory-pilot)

### Delta retained Actions memory trial

Open the [Actions export](../plugins/paused/delta/native/host_tests/README.md#delta-actions-pilot-fixture)
in the same named build. Select **Actions** and advance from rows 0–99 to
100–108 of 109. Return to the first window and open **Version 1 · action 4**
through its **Captured action** link. Verify byte offset 0, select
**Next byte window** to see 8,192, and return to 0. Open **Change data
feed** to read its initial member window on the same ready Worker.
[Actions measurements](TABLE_FORMAT_PLUGIN_PLAN.md#delta-retained-actions-memory-trial)

### Delta Preview memory trial

Open the ordinary 601-row fixture with the named Delta memory ceiling
build. Select **Preview data** and check rows 0–49, the six logical
columns, the value `row-1 · 真实` and the 4,096-character truncation
notice. Advance to rows 50–99 and return to rows 0–49. Open **Format
Workers** and verify the ready Delta epoch, 64 MiB Rust request limit and
96 MiB footprint trigger.
[Preview source and artifact record](TABLE_FORMAT_PLUGIN_PLAN.md#delta-preview-memory-trial)

### Delta Query memory trial

In the named Delta memory ceiling build, open the ordinary 601-row
fixture and run the following SQL on its Query page.

```sql
SELECT COUNT(*) AS matching_rows, SUM(id) AS sum_id
FROM data WHERE id >= 100 AND id < 150
```

Check the result of 50 and 6,225 and the four Plan phases. Run the same
SQL with the `/* prisena-test:memory-soft */` prefix. Expand **Failure
details** to see `operationMemoryLimit` and subject `rust-requests`.
Return to the same File, run the original SQL and verify the same result
and ready Worker epoch. Close the File and verify the delivered Run
still displays both values.
[Query source and artifact record](TABLE_FORMAT_PLUGIN_PLAN.md#delta-query-memory-trial)

## Storage Browser first-window native capture — 2026-11-04

The [fixed native capture](research/storage-browser-first-window-native-20261104.md)
binds 21 HDFS timing-directory opens to clean `fd93e046`: all showed the first
50 entries, 20 have complete matching stage triplets, and one fell after its
recording cutoff with no refill. First frame opportunity measured median
611.5 ms / p95 651 ms / maximum 655 ms in this debug/normal-frontend cohort.
Raw exports, the prespecified procedure, clock/coverage facts and all samples
are retained with the record. This does not measure physical paint or OS
Window creation, and does not close the remaining HDFS, default-path or
large-directory owner gates.

## HDFS Connection Check — scoped native observations, 2026-11-02

The [HD-3 native record](research/hdfs-connection-check-native-verification-20261102.md)
records actual Default key import, Check, restart/replacement, authentication
pause and explicit recovery at `e2c9bdd4` / `af400f5b`, with a Local Parquet
regression and partial appearance/keyboard observations. The user explicitly
selected the public Default key and its weak-protection warning stayed visible;
that historical run does not satisfy the master-password checklist. The appearance/settings
revision defect found on the first build was repaired and rechecked natively.
Legacy comparison and fixture cleanup passed in the recorded scope. The full
presentation matrix, C1/WP-H2, HD-6/Reader and default-switch gates remain open.
The separate [Master password record](research/hdfs-connection-check-master-native-verification-20261102.md)
binds native import, lock/cancel/unlock, restart, three server-side refusals and
explicit recovery, and the 12-per-minute Connection Check budget to `2d5e68a9`.
It also corrects the fixture probe's missing-versus-empty ETYPE-INFO2 reporting;
the application authentication policy is unchanged. This is a scoped HD-3
record, not complete vault, browser, Reader or presentation acceptance.
The earlier locked-session history is preserved in the
[continuation record](research/storage-browser-resume-verification-20261102.md#原生验收的实际边界).

## HD-6 HDFS browsing — scoped owner records

The [2026-11-04 continuation](research/hdfs-browser-owner-native-verification-20261104.md)
records actual reload/ABA/first-observe fencing, key-version pause/recovery,
shared foreground budget, minimum presentation and legacy refusal. It supplements
the earlier source-bound kind/mutation/identity/large-directory workflow; it does
not grant whole C1, Reader/Open, default-path or release qualification. The
execution checklist below remains the reference for separately unrun cohorts.

This is an execution checklist, **not a native acceptance record**. Use the
HD-8 [`browse` fixture](../spikes/hdfs-app-acceptance/README.md), an isolated
master-password vault and an exact App/Worker build. Each new fixture run has
new keys: the owner must import the current alice/bob keytabs through native
sheets. Record source commit, artifact hashes, appearance/window sizes and
separate `observe mark/diff` windows. The scoped HD-3 records above do not
qualify this new source composition.

The [2026-11-03 coordinator execution decision](research/storage-browser-native-cohort-decision-20261103.md)
also admits this session's pinned `read` fixture for browser-only footprint
cases when every listed observer/source condition is met. Record it explicitly
as `read`, including its reachable controlled DN; do not call it an exact
browse run or substitute it for Reader isolation, other C1 gates or HD-8's own
browse-fixture verification. This decision performs no native acceptance.

1. Check committed Mounts for `/acceptance/alice`, its ordinary file, a missing
   path, the symlink and a path through it, and `locked/`. Expect typed
   directory/not-directory/missing/symlink/permission refusals, not a generic
   ready flag. A successful check shows `ServerReported`, the first-batch count
   and server remainder. Observe at most one basic `getFileInfo` plus one
   location-free `getListing`; no DataNode or file-body activity.
2. Open alice's Root, expand `mixed/`, and verify Java signed-byte order,
   native paging and explicit/manual refresh. Opening a saved Connection or
   restoring configuration alone must not acquire credentials. Files have no
   Open/Open Copy action. The native root command remains disabled/refused in
   legacy mode.
3. Exercise directory→file, deletion/recreation, symlink and permission changes
   using the owned fixture switches. A changed `fileId` retires child bindings;
   missing/replaced/refused targets do not become an empty completed directory.
   Before the large-directory case, set `ls-limit 1000` outside the observation
   window; distinguish the 5000-entry limit from the earlier 64-batch request
   limit with smaller batches. Both report limited coverage, without silently
   rescanning an unreachable prefix.
4. Lock the vault with a populated Root: retained rows remain evidence, while
   new operations refuse acquisition without an unlock sheet or new KDC traffic.
   Unlock manually and explicitly retry. Exercise cancellation/window close,
   original-account retirement and the two independent alice/bob Roots. Alice
   cannot acquire bob's scope through cached metadata or a changed editor.
5. Edit the Mount/access while work is queued or in flight, including A→B→A;
   old work must stop and the Root await a new browsing gesture. Replace the
   WebView document using the existing B20 lifecycle procedure: an already
   accepted native Root activation may continue once with a new lease and fresh
   acquisition; old document commands/leases fail. Repeat with an unactivated
   configuration, an edit before the first observation, and a revoked/removed
   Root: none may gain automatic discovery from Engine existence or equal paths.
6. Repeat the Host-budget cases from HD-8 B-HD20. The 13th browsing request uses
   the existing Host budget and its actual retry time; it does not spend a second
   generic Browser credential quota. AuthPaused remains recoverable only through
   explicit Connection Check/new keytab, not a Root Check or browsing gesture.
7. Verify the Root form, result, coverage, manual recovery and Explorer in
   system/light/dark, at 400×270, with keyboard focus and accessibility names.
   Record any VoiceOver execution separately. Recheck ordinary Local/S3 use.
   Then quit normally and run fixture teardown with retained non-secret
   observations; keep vault/keytabs/passwords out of evidence.

These steps cover the implemented HD-6 parts of B-HD6/7/8/11/13–18/20.
B-HD19 performance, complete C1/WP-H2 qualification, HD-7 automatic calibration
and all Reader/Open/live-read/SQL gates remain separately tracked.

## Storage Browser owner session — all pending work packages

This run-sheet is **not an acceptance record** and changes no expected result.
It orders the six owner native smokes still pending on map
[#912](https://github.com/prisena/prisena/issues/912) — WP3
([#918](https://github.com/prisena/prisena/pull/918)), WP7
([#932](https://github.com/prisena/prisena/pull/932)), WP8
([#934](https://github.com/prisena/prisena/pull/934)), WP9
([#933](https://github.com/prisena/prisena/pull/933)), WP10b
([#936](https://github.com/prisena/prisena/pull/936)) and WP11b
([#937](https://github.com/prisena/prisena/pull/937)) — into one sitting with
few environment switches. Blocks cite step numbers; the steps and their
expected results stay in the [WP7](#storage-browser-wp7--owner-smoke-pending),
[WP8](#storage-browser-wp8-local-auto-calibration--owner-smoke-pending),
[WP9](#storage-browser-wp9--s3-owner-smoke-pending),
[WP10b](#sftp-connections-wp10b--owner-smoke-pending) and
[WP11b](#ftps-connections-wp11b--owner-smoke-pending) sections below and, for
WP3, in the [#912 WP3 comment](https://github.com/prisena/prisena/issues/912#issuecomment-6497124428).

Every step is tagged. **Must** is native UI or system behavior that no
automated evidence replaces: native sheets and file choosers, real FSEvents,
sleep and wake, network volumes, vault lock and unlock, appearance and
keyboard, the real WebView and app restarts, and a first browse through the
real App/Worker pair. **Extended** is behavior whose logic the named tests or
container-harness records already cover; running it natively only confirms
them again. Record a skipped Extended step as "not run, covered by …", never
as passed. D8 values and the other recommended defaults are not reviewed
here: the owner delegated them on 2026-10-31 and the coordinator adopted the
recommendations (#912); WP-P relabelled them “已按 owner 授权委托采纳（2026-10-31），可由测量修正”.

| Track | What runs | Attended time |
| --- | --- | --- |
| **A. WP-F gate** | the Must steps of WP3, WP7, WP8 and WP9 (Blocks 1–3) and their Local and S3 appearance checks (Block 6) | about 2 h |
| **B. All Must** | Track A plus the Must steps of WP10b and WP11b (Blocks 4–5) and their appearance checks | about 3½ h |
| **C. Everything** | Track B plus every Extended step and Blocks 7–8 | about 7¼ h |

WP-F (the default switch) waits for WP7, WP8 and WP9, so Track A comes first.
Preparation adds 20–40 minutes, mostly unattended builds, for every track.

**Open Copy (WP12).** The
[SFTP/FTPS Open Copy](#sftpftps-open-copy-wp12--owner-smoke-pending) checklist
is not part of tracks A–C and is not a WP-F gate. It needs the trusted SFTP
and FTPS Connections of Blocks 4–5, so run it after Block 5 with the same
servers and opt-in process, before Block 6's appearance pass (which can then
include its surfaces) and the teardown, or in a later sitting with the same
Preparation. Its Must steps take about 1¾ hours, plus an unattended fixture
build.

| Block | Mode | Environment | Must | Extended | Time, Must / all |
| --- | --- | --- | --- | --- | --- |
| 1 | legacy | Local fixture, S3 fixture | WP3 3 (first case); WP7 5 (legacy half) | WP3 3 (other cases); WP7 1 (legacy half); WP8 1 (legacy control) | 20 / 35 min |
| 2 | opt-in | Local fixture, case-sensitive image | WP7 1, 2 (Session/Run), 3 (reload); WP8 1, 2, 5, 6\*, 7 | rest of WP7 1–3; WP8 2 (case-sensitive), 3, 4, 6 (watcher), 7 (retirement), 8 | 50 / 105 min |
| 3 | opt-in | S3 fixture, AWS bucket | WP7 4 (Root close), 5; WP9 1 (focus and scroll), 2 | rest of WP7 4; WP7 7; WP9 1 (counts), 3–6, AWS range | 35 / 120 min |
| 4 | opt-in | SFTP server | WP10b 2 (sheets), 3, 5 (first browse), 7, 9 | WP10b 2 (refusals), 4, 5 (rest), 6, 8, 10 | 35 / 60 min |
| 5 | opt-in | FTPS servers | WP11b 2 (sheet), 3, 5 (first browse), 7, 10 | WP11b 2 (refusals), 4, 5 (rest), 6, 8, 9, 11 | 35 / 60 min |
| 6 | opt-in | every source | WP7 6, WP8 8 (appearance), WP10b 11, WP11b 12 | — | 25 / 25 min |
| 7 | opt-in | SFTP and FTPS servers | — | export/import of WP10b 8 and WP11b 8 | — / 10 min |
| 8 | legacy | none | teardown | WP10b 1, WP11b 1 | 5 / 20 min |

\* WP8 step 6 is Must only with a mounted SMB, AFP or NFS volume; without one
it is not run.

### Preparation

The [archived owner-session checkout](https://github.com/prisena/prisena/tree/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b)
contains the S3 and FTPS harnesses for this historical checklist. Run its
commands from the root of that checkout unless a step changes directory.
Quit Prisena before each command unless the step says otherwise.

**Record** for the result comment: `git rev-parse HEAD`; `sw_vers` and the
hardware; the build selection (`bun run dev` uses
`build-configs/all-formats-development.json` unless `PRISENA_BUILD_CONFIG` is
set); the App/Worker pair from the `prisena format worker:` line that
`./run-dev.sh` prints at start ([build identity](BUILD.md#build-identity));
`docker version --format '{{.Server.Version}}'`; and, for WP8,
`diskutil info / | grep Personality` and every network volume used.

**Session folder and defaults.** The development app keeps its main window
frame and AppKit panel defaults in the `prisena` defaults domain
(`~/Library/Preferences/prisena.plist`), outside the profile the next
paragraph separates. Save them first; the teardown puts them back (if
`defaults` says the domain does not exist, there is nothing to save, and the
teardown removes what the session created):

```sh
T="${TMPDIR:-/tmp}/prisena-owner-session"
mkdir -m 700 "$T"
defaults export prisena "$T/prisena-defaults.plist"
```

**Modes and a separate profile.** `./run-dev.sh` is `bun run dev`; it passes
its arguments to `tauri dev`, whose `--config` merges JSON into
`src-tauri/tauri.conf.json` when the Host is compiled. The identifier names
the app's configuration directory, so the session's Connection settings,
credential vault and workbench state (`workbench-state.json`) live in
`~/Library/Application Support/app.prisena.owner-session/` and the usual
`app.prisena.desktop` directory is not opened; the defaults saved above are
the part it does not separate. Each process freezes its mode at start. Legacy
mode (explicit fallback after WP-F):

```sh
env -u PRISENA_STORAGE_BROWSER_LEGACY PRISENA_STORAGE_BROWSER=0 ./run-dev.sh --config '{"identifier":"app.prisena.owner-session"}'
```

Default Local/S3 mode (WP-F candidate):

```sh
env -u PRISENA_STORAGE_BROWSER -u PRISENA_STORAGE_BROWSER_LEGACY ./run-dev.sh --config '{"identifier":"app.prisena.owner-session"}'
```

Explicit protocol opt-in mode (also used by the existing SFTP/FTPS/HDFS blocks):

```sh
env -u PRISENA_STORAGE_BROWSER_LEGACY PRISENA_STORAGE_BROWSER=1 ./run-dev.sh --config '{"identifier":"app.prisena.owner-session"}'
```

Copy the selected line whole for every start. Start one of them once
beforehand and quit: a cold Worker compile can take longer than three
minutes, and the first start with this `--config` (and the next start without
it) recompiles the Host.

**Profile checks.** Before that first start, and again after it with the app
running:

```sh
P="$HOME/Library/Application Support/app.prisena.desktop"
Q="$HOME/Library/Application Support/app.prisena.owner-session"
T="${TMPDIR:-/tmp}/prisena-owner-session"
test ! -e "$Q" && echo "no session profile yet"
ls -laT "$P" > "$T/usual-profile-before.txt" 2>&1
```

```sh
P="$HOME/Library/Application Support/app.prisena.desktop"
Q="$HOME/Library/Application Support/app.prisena.owner-session"
T="${TMPDIR:-/tmp}/prisena-owner-session"
test -d "$Q" && echo "session profile created"
ls -laT "$P" 2>&1 | diff "$T/usual-profile-before.txt" - && echo "usual profile unchanged"
lsof -c prisena 2>/dev/null | grep -F 'application-settings.lock'
```

The running Host holds its settings lock open, so the last line must name
only `app.prisena.owner-session/application-settings.lock`. Name every
Connection of the session `owner-session-…` (for example
`owner-session-wp3`, `owner-session-s3`, `owner-session-sftp`,
`owner-session-ftps-proftpd`). Before Block 7's import and Block 8's
**Reset all…**, which replace or remove every Connection of the open profile,
repeat the `lsof` line and check that the Connections list holds only
`owner-session-` names.

If a check fails, the override did not apply: quit, keep the default
identifier and move the usual profile aside instead. Start every mode
without `--config` from then on:

```sh
P="$HOME/Library/Application Support/app.prisena.desktop"
[ ! -e "$P.saved-for-owner-session" ] && mv "$P" "$P.saved-for-owner-session"
```

In this fallback the profile check before Blocks 7 and 8 is that
`$P.saved-for-owner-session` still exists. After the last quit, restore the
usual profile (the session's copy stays in `$P.owner-session` for the
teardown):

```sh
P="$HOME/Library/Application Support/app.prisena.desktop"
[ -d "$P.saved-for-owner-session" ] && [ ! -e "$P.owner-session" ] && mv "$P" "$P.owner-session" && mv "$P.saved-for-owner-session" "$P"
```

If there was no usual profile to move, the session's profile is `$P` itself;
delete it in the teardown instead.

**Using the app.** Only one development app can run at a time (Vite's port
1420 is strict, and the settings and the vault belong to one process). Quit
with ⌘Q and wait for the command to exit (Ctrl-C if it does not) before
switching modes. Choose a session master password at the first
saved-credential prompt: the default-key mode offers no lock, and the lock
steps need one ([Credential Vault](CREDENTIAL_VAULT.md)). Every start leaves
that vault locked: unlock it in Connections before a step that locks it. A
step that closes a Window assumes another one stays open; if the app quits,
start the same mode again.

**Reloading the WebView** (WP7 steps 3 and 5). Prisena has no Reload command
and its WebView offers no context menu; the debug build that `./run-dev.sh`
runs can be inspected from Safari instead. Turn on Safari's developer
features (Safari Settings ▸ Advanced), choose Develop ▸ this Mac's name ▸ the
Prisena page (`localhost:1420`), and in that Web Inspector press ⌘R or run
`location.reload()` in its Console. Afterwards
`performance.getEntriesByType('navigation')[0].type` returns `"reload"`, which
a hot module update never does. If Safari lists no Prisena page, a reload
cannot be done: quit and start the same mode with its command above. That
restart retires everything with the process but does not exercise document
retirement, so record the reload part as not run, covered by
`reload_fences_old_commands_and_retires_all_interests`.

**Secrets.** The SFTP and FTPS harnesses generate random secrets: never
print, record or screenshot them, and never paste one into the WebView. For
the session, pause or turn off clipboard history and any clipboard manager
(Spotlight's clipboard history, third-party managers, Universal Clipboard), or
delete their entries afterwards. To enter a harness secret, copy it without
its trailing newline, paste it into the native sheet with ⌘V and clear the
clipboard after every paste:

```sh
tr -d '\n' < FILE | pbcopy
pbcopy < /dev/null
```

S3 credentials are synthetic values you type. The only real ones, WP9's
scoped AWS keys (Extended), go from your password manager straight into the
native sheet, never into a file, a terminal or the result comment.

**Local fixture** (WP7, WP8). Run the whole block; its first line sets `F`,
so it also rebuilds the fixture after `rm -rf target/wp8-checks/owner-fixture`:

```sh
F=target/wp8-checks/owner-fixture
mkdir -p "$F/big" "$F/nested/deeper"
(cd "$F/big" && seq -f 'file-%05g.txt' 1 10001 | xargs touch)
touch "$F/CaseName" "$F/$(printf 'caf\303\251-nfc.txt')" "$F/nested/deeper/inner.txt" \
  "$F/$(printf '\344\270\255%.0s' $(seq 85))"
ln -s nested "$F/link-to-nested"
cp -R test-data/delta-json-v1 test-data/prisena-demo.parquet "$F/"
```

It holds a 10,001-entry directory, nested directories, `CaseName`, an NFC
name, a 255-byte CJK name, a directory symlink, a recognized Delta table and a
Parquet file for WP7 step 2's Session and Run. Several steps rename, replace
or move parts of it: rebuild it before Block 2 and before WP8 step 4. For WP8
step 2's NFC-to-NFD rename (APFS treats both forms as one name, so it goes
through a temporary name and keeps the visible spelling):

```sh
F=target/wp8-checks/owner-fixture
mv "$F/$(printf 'caf\303\251-nfc.txt')" "$F/tmp-rename" && mv "$F/tmp-rename" "$F/$(printf 'cafe\314\201-nfc.txt')"
```

For WP8 step 2's case-sensitive repeat (`hdiutil` warns that `create` is
deprecated; its successor, `diskutil image create`, offers no case-sensitive
APFS):

```sh
hdiutil create -size 256m -fs 'Case-sensitive APFS' -volname PrisenaCaseSensitive target/wp8-checks/case-sensitive.dmg
hdiutil attach target/wp8-checks/case-sensitive.dmg
cp -R target/wp8-checks/owner-fixture /Volumes/PrisenaCaseSensitive/
```

The first time the app reads that volume or a network volume, macOS may ask
whether to allow access to removable or network volumes; allow it and note it
in the record.

**S3 fixture** (WP3, WP7, WP9). The
[programmable loopback endpoint](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/storage-browser-s3-fixture/README.md)
serves every S3 step; keep it running in its own terminal from Block 1 to
Block 6:

```sh
cd spikes/storage-browser-s3-fixture && python3 -I s3_fixture.py serve
```

It listens on `127.0.0.1` only: S3 on 19084, its control port on 19085 and a
stall port on 19086. Each request prints an arrival line (`#N GET list …`)
and later its own completion line (`#N -> 200 …`); `ok` there means the
fixture finished writing, not that the client read the answer.
`python3 -I s3_fixture.py ctl …` from another terminal in that directory adds
failure rules, holds and releases responses, edits objects and reads the
request log (`ctl mark`, then `ctl stats --since <seq>`, counts the LISTs of
one step). Rules apply to the whole endpoint until their count runs out:
every `ctl add` below carries `--count`, and the newest matching rule wins.
To check that another Connection stays usable while one is failing (WP9 step
5), start a second instance, `python3 -I s3_fixture.py serve --port 19094
--control-port 19095 --stall-port 0 --log work/requests-2.jsonl`, and point a
second Connection at port 19094. To reset the fixture before a Must step:

```sh
cd spikes/storage-browser-s3-fixture
python3 -I s3_fixture.py ctl clear
python3 -I s3_fixture.py ctl release
python3 -I s3_fixture.py ctl outage off
python3 -I s3_fixture.py ctl state
```

`ctl state` must then show `"rules": []`, `"outage": false` and `"held": 0`.
Connections, all **Custom S3-compatible** with **Signing region** and
**Default bucket region** `us-east-1` and **Path style**:

- `owner-session-wp3`: **Base URL** `http://127.0.0.1:19084`, **Transport**
  **HTTP · cleartext**, **Anonymous**, Mount bucket `wp3` with an empty
  prefix. It is the WP3 slow server (every listing under `slow/` waits 10 s)
  with the `EncodingType` echo the opt-in path needs.
- `owner-session-s3`: the same Base URL and Transport with a saved credential
  holding synthetic values (signatures are not checked), Mount bucket `owner`:
  `big/` (5,000 keys), `dirs/d0/`–`d7/` (8 × 120), `page500/` (500), `meta/`
  (for `ctl` edits) and `names/` (special and raw names). For the expiry
  cases, fill the native sheet's **Expires at** (RFC 3339) a few minutes
  ahead.
- `owner-session-stall`: **Base URL** `https://127.0.0.1:19086`, **Transport**
  **HTTPS · system trust**, same Mount: the stall port accepts and never
  answers, so the TLS handshake and the connector's establishment deadline
  run out (WP9 step 4).

*AWS* (Extended only, owner-supplied): a disposable general bucket and scoped
keys in an AWS Regional Connection, for WP9's ordered-range acceptance (its
preamble).

**SFTP server** (WP10b), from `spikes/storage-browser-sftp/`:
`./serve.sh up` checks that Docker runs, builds the WP10a harness image and
starts the session-long container `prisena-sftp-owner` on `127.0.0.1:2222`
(`--port` changes it). Its names and port never meet the one-shot `run.sh`.
`up` prints the Ed25519 fingerprint the trust panel should show (this client
prefers Ed25519) and the paths of the synthetic credentials under the
Git-ignored `work/client/`: `id_ed25519` (its passphrase in `passphrase`) and
`password`, plus `id_rsa`, `link-to-key` and `over-16k` for WP10b step 2 (in
the key chooser, ⌘⇧G goes to a typed folder). `./serve.sh check` makes one
scripted SFTP session with a separate test key. The Connection
(`owner-session-sftp`) is host `127.0.0.1`, port `2222`, user `browse`; the
server log is `docker logs -f prisena-sftp-owner`. WP10b step 4's paths are
the file `/data/lookup/regular.txt`, the symbolic link to a directory
`/data/small/link-to-sub`, the missing `/data/nope`, the unreadable
`/data/noexec/f00` (its parent can be read but not searched, so LSTAT is
refused) and `/`; step 5's large directory is `/data/d100k`, and
`docker exec -u browse prisena-sftp-owner touch /data/small/added.parquet`
changes names on the server. `/data` is a Docker volume, and the entrypoint
can run again, so `docker stop` and `docker start` keep the accounts, the
fixtures and the current host key.

**FTPS servers** (WP11b): the WP11a cohort of WP11b's preamble
([harness README](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/storage-browser-ftp/README.md)). `up` also needs
Rust and, on its first run, network access to build the spike binary and
three images (Pure-FTPd from source). Run it once now, from
`spikes/storage-browser-ftp/`, as `python3 -I harness/run.py up` and then
`python3 -I harness/run.py down` (the images stay), so that Block 5's `up`
takes about 15 s. Its container names and ports are fixed and `up` recreates
`work/`. A `./run.sh` of that harness started during the session (an agent's
run, for example) removes the owner's FTPS servers: its `up` stops at
`ports in use`, then its `finally` runs `down`, which deletes the four
containers, the fixture volume and `work/secrets` and `work/tls`; the owner's
own `down` ends another run the same way. Pause such agent tasks for the
whole session, and check that `docker ps -a --filter name=prisena-ftp-spike`
lists nothing before `up`. The user is `spike`; after each `up` the password
is `work/secrets/ftp_pass` and the leaf digest `work/tls/leaf.sha256`.

**Teardown**, at the end of the last block, with Prisena quit, from the
repository root (the SFTP and FTPS servers may go after Block 7):

```sh
(cd spikes/storage-browser-ftp && python3 -I harness/run.py down)
spikes/storage-browser-sftp/serve.sh down --remove-image
hdiutil detach /Volumes/PrisenaCaseSensitive && rm -f target/wp8-checks/case-sensitive.dmg
rm -rf target/wp8-checks/owner-fixture
rm -rf "$HOME/Library/Application Support/app.prisena.owner-session"
```

If `hdiutil detach` reports the volume busy, quit what uses it (Finder,
Spotlight indexing finishes by itself) and run that line again; the image is
deleted only after a successful detach. Then restore the defaults and remove
the session folder:

```sh
T="${TMPDIR:-/tmp}/prisena-owner-session"
if [ -f "$T/prisena-defaults.plist" ]; then defaults import prisena "$T/prisena-defaults.plist"; else defaults delete prisena; fi
rm -rf "$T"
```

Stop the S3 fixture with Ctrl-C and delete its request log
(`rm -rf spikes/storage-browser-s3-fixture/work`), delete the Block 7 export,
and retire the AWS bucket and keys if they were made for the session. After
the fallback, run its restore line and delete the session's copy:
`rm -rf "$HOME/Library/Application Support/app.prisena.desktop.owner-session"`.
Both `down` commands report leftover containers and volumes; expect none.
Optionally, `python3 -I harness/run.py down --remove-images` (from
`spikes/storage-browser-ftp/`) removes the FTPS images, and
`docker image rm alpine:3.24` the base image if it was pulled for the
session.

### Order of work

Evidence paths: `wb/` is `crates/prisena-core/src/workspace_browser/`,
`core/` is `crates/prisena-core/src/`, `tauri/` is `src-tauri/src/`, Bun tests
are under `tests/`; tests marked *ignored* run only with `--ignored` in a real
environment. The SFTP harness records are under
`spikes/storage-browser-sftp/results/driver/`, the FTPS one is
`spikes/storage-browser-ftp/results/20261031-wp11b-review-fixes-macos-arm64.json`.

**Block 1 — legacy baseline: Must 20 min, all 35 min.** Start the S3 fixture
and the legacy mode.

1. Must — WP3 steps 2–3, first case, with `owner-session-wp3` (step 1's
   server is the fixture): close the Root while the fixture shows the slow
   listing's arrival line, and keep using another Window.
2. Extended — WP3 step 3's other cases. Window close:
   `tauri/host.rs` `workspace_commands_and_window_retirement_do_not_wait_for_recognition_io`;
   Connection deletion: `core/workspace_root.rs`
   `revoked_listing_does_not_publish_entries_or_cache`; rebinding:
   `core/workspace_root.rs` `remove_stops_retries_and_holds_the_slot_until_drain`.
   The deletion case removes the test Connection: create it again with the
   same name for the rebinding case, and keep it for Block 3.
3. Extended — the legacy half of WP7 step 1 and WP8 step 1's legacy control:
   `tests/workspace-browser-explorer.test.tsx` ("candidate directories open
   from the legacy keyboard menu and arrows still disclose"); WP8 changed no
   legacy code.
4. Must, last — the legacy half of WP7 step 5, with `owner-session-s3`: lock,
   expand and page `big/`, reload (see Preparation). Unlock, then quit.

**Block 2 — opt-in Local: Must 50 min (40 without a network volume), all
105 min.** Rebuild the fixture and start the opt-in mode. This mode serves
Blocks 2–7; Block 3 item 9 and any reload done by restarting start it again
with the same command.

1. Must — WP7 step 1: browse, page and hold keyboard focus in the fixture,
   and open `delta-json-v1` with Shift+F10. Extended — its symlink swap and
   recognition invalidation: `wb/application/migration_tests.rs`
   `cr2_local_open_uses_held_descriptor_and_rejects_changed_row`,
   `cr2_recognition_commits_paid_evidence_and_invalidates_rules_and_owner`.
2. Must — WP7 step 2's Session and Run: keep a Session of
   `prisena-demo.parquet` and a completed Run open, close the Root, and use
   both (no automated test covers this). Extended — the rest:
   `wb/application/tests.rs`
   `b13_leases_are_independent_and_cross_window_references_refuse`;
   `wb/application/migration_tests.rs`
   `native_roots_in_different_windows_have_distinct_local_account_keys`;
   `tauri/host.rs` `workspace_paths_focus_their_owner_and_an_occupied_window_opens_another`.
3. Must — WP7 step 3's reload (see Preparation): reload the WebView while a
   listing is in flight; old leases retire, no late rows, browsing works
   again. Extended — receipts, lease caps, deadlines, lost replies and the
   paused consumer: `wb/application/tests.rs`
   `reload_fences_old_commands_and_retires_all_interests`,
   `owner_lease_count_never_exceeds_policy_when_receipts_are_lost`,
   `replay_does_not_duplicate_leases_and_native_refusal_is_a_receipt`;
   `wb/application/migration_tests.rs`
   `cr2_receipt_confirmation_precedes_s3_prepare_and_first_event`,
   `review_unconfirmed_receipts_do_not_starve_another_window`,
   `review_unconfirmed_leases_have_owner_cap_and_expire_with_payment`,
   `review_confirmation_deadline_retires_an_otherwise_valid_lease`,
   `review_production_pump_paces_segmented_snapshot` (ignored);
   `tests/storage-browser-native-port.test.ts`.
4. Must — WP8 step 1, and step 2 on the startup volume (the NFC-to-NFD rename
   is in Preparation). Extended — step 2 on
   `/Volumes/PrisenaCaseSensitive/owner-fixture`:
   `wb/application/local_sync_tests.rs`
   `fake_changed_hint_b22_reconciles_actual_case_and_normalization_spelling`,
   `native_wp8_spelling_refresh` (ignored).
5. Extended — WP8 steps 3–4. Root changes: `wb/application/local_sync_tests.rs`
   `native_wp8_root_changed_refuses_replacement` (ignored),
   `fake_root_changed_refuses_old_open_even_after_old_path_is_recreated`;
   `wb/driver/local/tests.rs` `native_root_changed_is_explicit` (ignored).
   Continuous change: `wb/application/local_sync_tests.rs`
   `fake_b08_handoff_flood_keeps_scanning_and_delivering_after_first_screen`;
   `wb/driver/local/watch.rs`
   `fake_checkpoint_rollback_and_wake_keep_one_gap_without_stale_high_water`.
   Steps 2–3 rename, replace and move the fixture: rebuild it and select it
   again before step 4.
6. Must — WP8 step 6 on a mounted network volume, then step 5 (sleep and
   wake). For step 6, create a dedicated, disposable directory on that volume
   as the Root and make every change from the other machine only inside it.
   Extended — step 6's watcher-unavailable case: `wb/driver/local/tests.rs`
   `cr3_failed_watch_start_produces_persistent_polling_until_activation`;
   `wb/application/local_sync_tests.rs`
   `fake_cr3_polling_reasons_survive_observed_rounds_status_and_complete`,
   `native_wp8_activation_retries_tracking_and_clears_polling_reason` (ignored).
7. Extended — WP8 step 8 without its appearance checks:
   `wb/application/local_sync_tests.rs`
   `local_b31_forward_reach_uses_default_and_small_slices`,
   `local_b31_idle_continuation_pays_beyond_watchers_until_last_owner`;
   `wb/application/local_sync_tests/measurements.rs`
   `wp8_million_directory_memory` (ignored).
8. Must, last — WP8 step 7's vault lock (unlock first, so that the step can
   lock it; unlock again afterwards). Extended — its retirement part:
   `wb/application/local_sync_tests.rs`
   `local_b11_vault_lock_does_not_stop_credential_free_calibration`;
   `wb/driver/local/sync.rs`
   `fake_handoff_keeps_process_fd_payment_after_watch_task_exit`.

**Block 3 — opt-in S3: Must 35 min, all 120 min.** Every rule below ends by
its own count; the reset before item 9 clears anything left.

1. Must — WP7 step 4's first case with `owner-session-wp3`: close the Root
   during the slow listing and use another Window. Expect no late rows and no
   new arrival line (`#N GET list …`) in the fixture terminal after the close;
   the dispatched listing still prints its own completion line
   (`#N -> 200 …`), which is not a new dispatch. Extended — its Window-close
   and revocation repeats: `wb/application/migration_tests.rs`
   `b23_b24_inflight_s3_close_and_revoke_do_not_publish_late_rows`. Then WP3
   step 4 (delete that Connection).
2. Must — WP9 step 1's focus and scroll with `owner-session-s3`: one window
   on `big/`; while a background refresh passes, rename inside it
   (`ctl rename big/part-00010.parquet big/part-00010-renamed.parquet`) and
   keep keyboard focus and scroll. Extended — LIST counts with one and with
   6–8 windows (`dirs/d0/`–`d7/`), fair sweep and forward traversal:
   `wb/driver/s3/tests/wp9.rs`
   `wp9_refresh_uses_the_current_window_and_preserves_forward_enumeration`,
   `wp9_r1_background_quota_leaves_explicit_next_and_its_checkpoint_usable`,
   `wp9_measure_window_refresh_requests_scale_with_windows_not_directory_size`
   (ignored).
3. Extended — WP9 step 3 (`ctl add hold-headers --prefix big/ --count 1`,
   then lock, expiry, revocation or an edit, then `ctl release`):
   `wb/driver/s3/tests/wp9.rs`
   `wp9_b11_generation_expiry_keeps_a_dispatched_result_but_fences_the_next_attempt`,
   `wp9_b24_real_access_revoke_refuses_dispatched_http_result`,
   `wp9_b24_edit_alone_keeps_the_dispatched_original_binding_valid`.
4. Extended — WP9 step 4 (`owner-session-stall`, then
   `ctl add hold-headers --seconds 20 --count 1` and
   `ctl add hold-body --seconds 20 --count 1`): `wb/driver/s3/tests/native.rs`
   `native_http_tls_establishment_uses_the_connector_timeout`,
   `a_list_response_may_take_longer_than_the_connect_budget`,
   `native_http_header_and_body_timeouts_are_endpoint_unavailable`.
5. Extended — WP9 step 5 (`ctl add status --code 503 --retry-after 1 --count 3`;
   one `ctl add status --code 429 --count 1` per `--retry-after` form, `1`,
   `date+30`, `soon` and `120`; `--code 403 --count 1`; `--code 401 --count 1`;
   the second instance above for the other Connection):
   `wb/driver/s3/tests/wp9.rs`
   `wp9_retry_after_and_endpoint_circuit_bound_new_work_and_probe_without_events`,
   `wp9_retry_after_is_respected_and_capped_by_the_frozen_slice`,
   `wp9_revocation_interrupts_retry_after_without_another_dispatch`,
   `wp9_b15_permission_recovery_without_a_notification_is_budgeted`,
   `wp9_b15_authentication_pause_does_not_claim_automatic_recovery`;
   `wb/driver/s3/transport.rs`
   `wp9_retry_after_parses_bounded_delay_seconds_and_http_dates`.
6. Extended — WP9 step 6 (`names/`, `page500/`, and `ctl add … --count 1` with
   `bad-encoding`, `raw-bytes`, `no-echo`, `oversized`, `chunked`,
   `truncate-body` or `malformed --variant …`): `wb/driver/s3/tests.rs`
   `url_encoded_names_distinguish_spaces_from_literal_plus`,
   `bad_key_encoding_is_counted_without_replacement_or_collisions`,
   `xml_invalid_keys_are_counted_and_invalidate_the_whole_document`,
   `malformed_successful_xml_is_never_an_empty_directory`,
   `compatible_response_without_encoding_echo_fails_closed`;
   `wb/driver/s3/tests/native.rs`
   `native_http_content_length_refuses_oversized_body_before_reading_it`,
   `native_http_streams_chunks_before_the_body_is_complete`;
   `wb/driver/s3/tests/wp9.rs`
   `wp9_b16_real_http_rejects_large_inputs_and_counts_actual_batches`.
7. Extended — WP7 step 7 (vault lock; `ctl add status --code 401 --count 1`
   or `--code 403 --count 1`; **Revoke Previous Revisions**; **Expires at**;
   `ctl outage on` and `off`; `ctl add status --code 503 --count 3`;
   `ctl add hold-headers --seconds 60 --count 1`, past the 30 s request
   limit) and the review repair gates after WP7's steps:
   `wb/application/source.rs`
   `review_access_failures_keep_configuration_credentials_and_internal_errors_distinct`;
   `wb/application/migration_tests.rs`
   `review_open_refusals_do_not_flatten_capacity_revocation_and_changed_rows`,
   `review_rebinding_failure_fences_old_open_authority`,
   `review_registry_read_failure_keeps_rows_and_publishes_recovery`;
   `core/host.rs` `review_disabled_browser_mode_keeps_service_uninitialized`;
   `tests/workspace-browser-rows.test.ts`.
8. Extended — WP9's ordered range on the AWS bucket (its preamble),
   repeating step 1's browsing there.
9. Must, last — reset the fixture (Preparation) and check `ctl state`, then
   the opt-in half of WP7 step 5 with `owner-session-s3`, including one quit
   and relaunch with the opt-in command for its restored configurations, and
   WP9 step 2. `ctl mark` before the Connection edit and `ctl stats --since`
   after it show that no LIST left before the next gesture. Unlock before
   going on.

Blocks 1–3 complete every WP7, WP8 and WP9 Must step except appearance. For
Track A, run Block 6's Local and S3 checks now (the fixture still running),
then tear down.

**Block 4 — opt-in SFTP: Must 35 min, all 60 min.** `./serve.sh up` (see
Preparation). Each Connection makes at most 4 connection attempts per minute,
first contacts and failures included, and refreshes of its open folders use
some of them. Except in step 6, when Check Path answers with the 4-attempt
sentence, **wait one minute** and repeat.

1. Must — WP10b step 2's native sheets: the server and user lines, the
   protected key with a wrong then the right passphrase, the password sheet,
   and the Check Connection sentence. Extended — its refusals (RSA key, link,
   oversized file, form): `core/sftp_credential.rs`
   `admission_refuses_rsa_unbounded_derivation_and_wrong_passphrases_before_the_vault`;
   `wb/driver/sftp/credential.rs`
   `import_admission_applies_the_driver_rules_and_verifies_the_passphrase`;
   `tauri/macos_sftp_credential_sheet.rs`
   `key_file_read_refuses_links_directories_and_sizes_before_reading`;
   `core/sftp_settings_migration_tests.rs`
   `sftp_names_and_users_refuse_unsafe_characters_at_every_entry`;
   `tests/sftp-connection-form.test.tsx`. The key chooser keeps macOS's alias
   resolution, so choosing `link-to-key` may hand over its target; record it
   if the link case cannot be produced.
2. Must — WP10b step 3 (two attempts).
3. Extended — WP10b step 4, its six checks split over two minutes (**wait one
   minute** after the third): `wb/application/sftp_source/tests.rs`
   `the_mounted_root_check_lstats_the_path_in_its_parent_and_never_reads_files`;
   harness `behaviors.json`; `tests/sftp-trust.test.ts`.
4. Must — WP10b step 5's first browse: open the Mount and expand
   `/data/small`. Extended — the rest of step 5 and step 6:
   `wb/application/sftp_source/tests.rs`
   `sftp_open_requires_copy_and_the_status_discloses_per_operation_acquisition`;
   harness `list-d100k-ra4.json`; `wb/core_tests.rs`
   `sftp_background_logins_cannot_spend_the_foreground_login_reserve`;
   `tests/ftps-review-regressions.test.tsx` ("only an attempt-budget refusal
   names the 4 connection attempts"). After step 6, **wait one minute**.
5. Must — WP10b step 7, with `./serve.sh rotate` to replace the host key (it
   prints the new fingerprints, Ed25519 first).
6. Extended — WP10b step 8 without its export/import (Block 7 does both
   protocols' at once) and step 10, with `docker stop prisena-sftp-owner` and
   `docker start prisena-sftp-owner` (or `docker pause` and `unpause`); three
   backoff retries (60, 120, 240 s) take about seven minutes. After step 8's
   edit to another port, use **Edit Access** to return to port 2222 and
   confirm the key again (a first contact). Evidence:
   `core/sftp_settings_migration_tests.rs`
   `trust_mutations_follow_epochs_and_the_endpoint`,
   `portable_v5_reads_and_portable_v7_carries_sftp_access_but_never_trust`,
   `deleting_importing_or_resetting_drops_host_key_observations`;
   `wb/application/sftp_source/tests.rs`
   `an_unreachable_server_recovers_by_budgeted_calibration_without_a_gesture`;
   `wb/core_tests.rs` `sftp_recovery_backs_off_exponentially_from_the_calibration_floor`.
7. Must, last — WP10b step 9.

**Block 5 — opt-in FTPS: Must 35 min, all 60 min.** From
`spikes/storage-browser-ftp/`, run `python3 -I harness/run.py up`. The same
4-attempt rule applies: besides WP11b's own minute waits, when Check Path
answers with the 4-attempt sentence outside step 6, **wait one minute** and
repeat. Name the Connections `owner-session-ftps-…`.

1. Must — WP11b step 2's password sheet (server, TLS mode and user lines;
   the password from `ftp_pass`; the Check Connection sentence). Extended — its
   form refusals: `core/ftps_settings.rs`
   `connection_settings_refuse_plaintext_anonymous_or_unbounded_values`;
   `core/ftps_settings_migration_tests.rs`
   `ftps_names_and_users_refuse_unsafe_characters_at_every_entry`;
   `core/ftps_credential.rs`
   `admission_refuses_empty_oversize_and_control_line_breaking_passwords`;
   `tests/ftps-connection-form.test.tsx`.
2. Must — WP11b step 3.
3. Extended — WP11b step 4: the FTPS harness record's `mlst_root_probe` and
   `auth_tls_refused_by_tls_disabled_listener`; `wb/application/ftps_source/tests.rs`
   `the_mounted_root_check_lists_the_path_once_and_classifies_every_outcome`,
   `mlst_types_the_mount_path_before_it_is_listed`,
   `missing_mlsd_and_refused_tls_or_protection_are_not_qualified`.
4. Must — WP11b step 5's first browse of the ProFTPD `/skips` Mount.
   Extended — its added name, the Pure-FTPd truncation and step 6:
   `wb/application/ftps_source/tests.rs`
   `a_legal_end_is_server_reported_and_a_truncation_notice_is_known_truncated`,
   `ftps_open_requires_copy_and_the_status_discloses_per_operation_acquisition`;
   `wb/core_tests.rs` `ftps_background_attempts_cannot_spend_the_foreground_reserve`.
5. Must — WP11b step 7. Its `down` and `up` give every server a new
   certificate and password and reseed the fixtures (step 5's `added.csv` is
   gone): read `ftp_pass` and `leaf.sha256` again. The vsftpd and Pure-FTPd
   2122 Connections of steps 4–5 now meet a changed certificate with a stale
   password; leave them for Block 7's import.
6. Extended — WP11b steps 8 (without its export/import), 9 and 11. After step
   8's edit to another port, use **Edit Access** to return to port 2124 and
   trust the certificate again (a first contact, counted in that minute's four
   attempts). Evidence: `core/ftps_settings_migration_tests.rs`
   `certificate_trust_mutations_follow_epochs_and_the_endpoint`,
   `portable_v6_reads_and_portable_v7_carries_ftps_access_but_never_trust`;
   `wb/application/ftps_source/tests.rs`
   `first_contact_reads_no_password_and_then_names_a_missing_one`,
   `an_unreachable_server_recovers_by_budgeted_calibration_without_a_gesture`;
   `wb/driver/ftp/tests.rs`
   `first_contact_and_changed_certificates_are_reported_before_any_credential`;
   the harness record's `certificate_seam` (implicit FTPS); `wb/core_tests.rs`
   `ftps_recovery_backs_off_exponentially_from_the_calibration_floor`.
7. Must, last — WP11b step 10. Keep its untrusted Pure-FTPd 2123 Connection
   for Block 6.

**Block 6 — appearance: 25 min (15 for Track A).** Reset the S3 fixture first
and check `ctl state` (Preparation). With every source still configured, run
WP7 step 6, WP8 step 8's appearance checks, WP10b step 11 and WP11b step 12.
Switch system, light and dark once each and check every source in each, then
the 400×270 minimum (bottom panel closed, as WP11b step 12 notes) and a
keyboard-only pass. The native sheets need a first contact: use the untrusted
Pure-FTPd 2123 Connection, and for SFTP add a second Connection,
`owner-session-sftp-2`, to `127.0.0.1:2222`. Before the teardown, drag the
window back to its usual size; the teardown also restores the saved defaults.

**Block 7 — export and import (Extended): 10 min.** First repeat the profile
check (Preparation). Then do the export/import parts of WP10b step 8 and
WP11b step 8 together: export once (the file holds no secrets; save it
outside the repository), import it once and check both steps' expectations on
the SFTP and FTPS copies. Import replaces every Connection of the open
profile, S3 included, with copies that have new identities and no credentials
or trust. Keep the file for Block 8, then quit.

**Block 8 — legacy rows and teardown: Must 5 min (teardown), all 20 min.**
Extended — start the legacy mode (no server is needed), repeat the profile
check, and run WP10b step 1 and WP11b step 1 on the imported rows, using the
Block 7 file for their import check; their reset check (**Reset all…**)
removes every Connection of the open profile. Evidence:
`tauri/connection_runtime.rs`
`without_the_storage_browser_every_sftp_entry_is_refused`;
`core/sftp_settings_migration_tests.rs`
`every_mutation_of_an_sftp_row_is_classified_for_the_opt_in_gate`;
`core/ftps_settings_migration_tests.rs`
`every_mutation_of_an_ftps_row_is_classified_for_the_opt_in_gate`;
`tests/sftp-connection-form.test.tsx`, `tests/ftps-connection-form.test.tsx`.
Quit and tear down.

### Result checklist

Paste into a #912 comment and fill it in. Keep failures and server, provider or
profile limits apart from passes, as each section asks; write "not run,
covered by …" for skipped Extended steps.

```markdown
**Storage Browser owner native session** (LOCAL_ACCEPTANCE run-sheet)

- Date; track (A WP-F gate / B all Must / C everything); blocks run:
- Commit:
- macOS and hardware:
- Build selection:
- App/Worker pair (`prisena format worker:` line):
- Profile: owner-session identifier (checks passed) / fallback rename; defaults exported and restored:
- Reload method: Web Inspector / restart (reload part not run):
- Docker Desktop:
- Start-volume APFS personality; case-sensitive image; network volumes (type, systems):
- AWS bucket region (Extended):

| Work package | Must steps: result | Extended steps: run or "covered by" | Notes |
| --- | --- | --- | --- |
| WP3 #918 | 3 first case: pass / fail | 3 other cases: | |
| WP7 #932 | 1, 2 (Session/Run), 3 (reload), 4 (Root close), 5 (both halves): pass / fail | rest of 1–4, 7, review gates: | |
| WP8 #934 | 1, 2, 5, 6 (volume), 7: pass / fail | 2 (case-sensitive), 3, 4, 6 (watcher), 7 (retirement), 8: | step 6 volume types: |
| WP9 #933 | 1 (focus and scroll), 2: pass / fail | 1 (counts), 3–6, AWS range: | |
| WP10b #936 | 2 (sheets), 3, 5 (first browse), 7, 9: pass / fail | 1, 2 (refusals), 4, 5–6, 8, 10: | |
| WP11b #937 | 2 (sheet), 3, 5 (first browse), 7, 10: pass / fail | 1, 2 (refusals), 4, 5–6, 8, 9, 11: | |
| WP12 #940–#960 (if run; its own section) | 1–8, 9a, 10, 11: pass / fail | 1 (key under review), 9b, 9c and the named tests: | server slowing used: |

**Appearance** (Must): system, light, dark; 400×270 minimum; keyboard only.
WP3 and WP9 changed no frontend code.

| Work package | Surfaces | System | Light | Dark | 400×270 | Keyboard | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| WP7 step 6 | Explorer Local and S3 rows, two Windows, reconnect | | | | | | |
| WP8 step 8 | Local status and polling disclosures, paging past 10,000 entries | | | | | | |
| WP10b step 11 | SFTP form, trust panel, check result, Explorer, host-key sheet | | | | | | |
| WP11b step 12 | FTPS form, certificate panel, check result, Explorer, certificate sheet | | | | | | |
| WP12 step 1 (if run) | Open Copy rows, Opening Tab while copying, copy File Tab, Document, Properties | | | | | | |

- Failures:
- Server, provider and profile limits:
- Not run, and why:
```

## Storage Browser WP7 — owner smoke pending

This checklist is **not an acceptance record**. Coordinator-approved
[ADR-0239](decisions/0239-complete-storage-browser-native-integration-seams.md)
implements effective Slice admission, paid recognition, descriptor-relative
Browser Open and deferred source preparation. Rust tests include Local/S3 Open,
S3 in-flight close/revoke, receipt confirmation and original mount-lease handoff.
Full UI/Open parity is still pending as listed in
[Architecture](ARCHITECTURE.md#remaining-parity-and-acceptance-gates).
No native application smoke was performed for this candidate.

The internal switch is native and process-frozen. The WP-F candidate defaults
to Local/S3 Storage Browser when the variable is unset; use
`PRISENA_STORAGE_BROWSER=0 bun run dev` for legacy. Presence of
`PRISENA_STORAGE_BROWSER_LEGACY` (even `0`) forces legacy and overrides `=1`.
Explicit `=1` is still required by HDFS/SFTP/FTPS. A WebView flag cannot change
this choice. The [gate inventory and default-mode run-sheet](research/storage-browser-default-path-gates-20261103.md)
separate prior observations from pending WP-F merge/native acceptance; legacy
deletion remains an independent PR. Record the exact commit,
build selection, App/Worker pair and macOS version. BrowserPolicy numbers
are D8 values adopted under the owner's delegated authorization (2026-10-31), revisable by measurement.

1. In each mode, select the same disposable Local folder with 10,000 files,
   nested directories, long/non-ASCII names and a symlink. For a recognized
   table directory, use Shift+F10/menu key and Open; keep Enter/arrow disclosure
   compatible with legacy. Expand, collapse,
   manually refresh, page forward/backward and hold keyboard focus while
   entries change. Verify the bounded retained window and honest coverage;
   WP8 now enables Local auto calibration in the new path only; use the WP8
   checklist below for that behavior. Verify
   declared recognition, ambiguity, changed markers/rule invalidation and
   opening through the shared RootHandle; replace an intermediate directory
   with a symlink between listing and Open and require refusal (B03/B19/B31).
2. Open two observations in one owner and close only one. Keep an Inspection
   Session and a completed Run open, then close the Root; those retain their
   original source Revision. In a second native Window, reject references
   copied from the first. Preserve the existing UI rule that selecting a Root
   already owned by another Window focuses that owner; same-path independent
   owner isolation is additionally a native-service unit scenario (B13).
3. Reload/navigate the actual WebView with observations and an in-flight
   listing. Verify every old document lease is retired, late events cannot
   populate the new document, and command sequence restarts safely. Delay the
   receipt-confirmation command and require zero initial source work/events.
   Hold more than the adopted 32 unconfirmed leases in one Window; another
   Window must still browse. After the adopted 30-second deadline, old
   confirmations must fail and payments return (both D8 values, adopted 2026-10-31).
   Lose both confirmation replies: require a translated failure and Retry,
   followed by release/observe recovery, never permanent Loading. Repeated
   lost observe receipts must meet the policy-derived per-owner lease cap;
   reload reclaims those leases. Use a paused Channel consumer to exercise a
   segmented first snapshot, late receipt, ACK/reset, spent cursor refusal,
   old-epoch Status and bounded pending releases (B09/B10/B13).
4. Use the slow loopback S3 server in map #912's WP3 smoke comment, with
   `<EncodingType>url</EncodingType>` added to its `ListBucketResult` (the
   opt-in S3 Driver refuses a compatible-endpoint page without that echo), or
   the `wp3` bucket of the
   [S3 fixture](https://github.com/prisena/prisena/blob/4b1d1a6a83dc261de9bb3ba12e7dfae8b081e07b/spikes/storage-browser-s3-fixture/README.md), which echoes
   it. With a listing already dispatched, synchronously close the Root, then repeat
   with Window close, while another Window remains interactive. Require no
   late rows and no new dispatch after stop. Repeat with explicit previous
   revision revocation; late completion must be refused (B23/B24).
5. Mount S3, then lock the vault before expanding the Root. In both legacy
   and the opt-in path, a valid WP7 mounted Generation must still support
   explicit expansion/paging without another acquisition; reload preserves
   that handoff. On the opt-in path only, subsequent background calibration
   must pause fresh acquisition with CredentialUnavailable, without a sheet.
   Follow the WP9 checklist below for unlock recovery. Issued operations keep
   their original completion rule; a new/invalid mount cannot bypass acquisition.
   Separately edit Connection access and Mount scope. Keep the old projection
   marked “configuration changed”; wait without a gesture and require zero
   new HTTP/login work. The next gesture inside that Root activates only its
   current configuration after native authorization. An old Session/Run keeps
   its original Binding; revoke is a separate test. Reload during the waiting
   state must not log in. Restored, inactive configurations stay inactive
   (B11/B24/B29). HDFS remains on its existing gated path; do not use this smoke
   to enable HDFS, SFTP or FTPS.
6. Compare Local/S3 rendering in system/light/dark appearances, at 400×270 and
   larger sizes, with two native Windows. During reconnect, use Tab, arrows,
   expand/collapse, Enter and visible focus; confirm focus/selection stays
   within retained evidence and stale scopes have an explanation (B20).
7. Use explicit loopback failures to distinguish credential unavailable,
   authentication refusal, revoke, expiry, endpoint outage, throttle and
   operation deadline in translated UI. No raw provider messages, tokens,
   expected identities or credential material may enter WebView data.

The test-environment comparison command is
`cargo test -p prisena-core --locked --features storage-browser-measurements wp7_migration_comparison -- --ignored --nocapture`.
Its isolated old/new Rust heap peaks, paid reservations and explicit Local
operation counts are in Architecture; the new path uses the real start() pump. It is not native application acceptance. For presentation only,
run `bun run dev:browser` and open `http://localhost:1420/?storageBrowser=mock`;
repeat light/dark and minimum viewport checks. On the resumed 2026-10-30 run,
Chrome's native automation fallback became available after the initial browser
host/cgWindowNotFound errors. Browser Mock's Data tree was visually checked in
System, Light and Dark; the locked folder expanded by keyboard and displayed
its credential pause/recovery text. Chrome's Responsive controls confirmed
400×270 in both Light and Dark. At that size the existing Dock temporarily
suppressed the sidebars; the workbench and appearance controls remained
accessible. Appearance was restored to System and the QA window closed.
After the CR-1 rebase, the current working tree (including the per-lease Channel and child-first
Rebinding fixes) was checked again using
`bun run dev:browser --port 1497`: Light/Dark and confirmed 400×270
viewports passed the same presentation inspection. The dedicated QA window
was closed after restoring System appearance and metadata columns. These
observations are presentation evidence only, not native B20 acceptance. The
CR-2 working tree was checked again on 2026-10-30 with the same command: Data's
10-row tree, keyboard expansion of the locked folder, Light/Dark and confirmed
400×270 Responsive viewports. The existing Dock suppresses sidebars at that
size. System appearance and metadata columns were restored, and both QA and
DevTools windows were closed. This remains Browser Mock evidence only.

The review repair gates additionally require: a failed mode read followed by a
successful native choice recovers the Explorer; disabled mode leaves the Browser
service/pump/listener absent; registry lookup failure retains rows with a visible
error; rebind capacity failure prevents old Open; capacity/revocation/changed-row
Open errors remain distinct. Repeat concurrent close/revoke and peer gesture/ACK
with the process-shared scheduler. Commands waiting on core bookkeeping dispatch
off the native UI thread. These are smoke instructions, not an acceptance record.

## Storage Browser WP8 Local auto calibration — owner smoke pending

**未执行 native 应用验收。** 下列步骤由 owner 在真实 macOS App/Worker 上执行，
不能以 Rust 测试、进程内 FSEvents 或 Browser Mock 代替。记录 Git commit、
macOS/硬件、APFS 是否区分大小写、网络卷类型、build selection、App/Worker
配对、外部修改方式和可见结果。D8 数值已按 owner 授权委托采纳（2026-10-31），可由测量修正。

1. **准备与开关（B20/B31）。** 在 `target/wp8-checks/` 建可丢弃的 Local
   fixture：至少 10,001 个普通文件、子目录、大小写名字、NFC/NFD 名字和
   symlink；超大目录可使用 Architecture 的百万项测试命令生成并测量。
   新进程用 `PRISENA_STORAGE_BROWSER=1 bun run dev` 启动，从原生 picker 选择
   fixture。确认观察回执后才启动 watcher/扫描。首屏不等待 FSEvents 启动：
   首批行可先出现并显示 “Catching up…”，watcher 启动后的一次有界重新校准
   完成后才转为普通 Observed 状态；记录首屏时间和这一转换。另启 legacy
   回退进程作对照；WP8 本身不更改 legacy 的刷新行为。
2. **外部变化与身份（B03/B22）。** 在 Finder/另一个 Terminal 增删文件、
   将 `CaseName` 改为 `casename`，将 NFC 名字经临时名字改为 NFD；分别在
   大小写敏感/不敏感 APFS 上重复。无需手动刷新应看到实际新拼写，旧名字
   不因旧拼写仍可解析而保留。展开子目录后删除并重建它；在列举与 Open
   之间把中间目录替换为 symlink。旧 cursor/后代/同一已观察对象 Open 必须
   拒绝；不能按旧显示路径自动跟随替代目录。
3. **RootChanged（B03）。** 外部移动或删除整个 Root，再在旧路径创建同名
   Root 和同名文件。旧投影应保留失效/拒绝状态，旧 Open/advance 不得访问
   replacement。当前实现保守拒绝旧绑定，需明确重新选择 Root；自动重绑
   不是此验收目标。保持独立 Inspection Session/Run，确认 Browser 退役不
   改写其原始 source binding。
4. **持续变化和缺口（B08）。** 在新 fixture 持续创建/改名/删除，浏览和
   翻页同时进行；首屏和已完成批次应推进，状态可以持续 CatchingUp/Stale，
   不等待全树静止，也不显示 caught-up/原子快照。大批外部修改若确实触发
   dropped/overflow，记录原生原因和有界校准结果；未触发真实 overflow 时
   不声称完成该 native 场景，保留合成提示测试作为设计证据。暂停消费后
   恢复，要求受控 reset 和有界窗口，不累计无限 JS 行。
5. **sleep/wake（B08/B20）。** 保持观察，使用 macOS 系统菜单睡眠并唤醒；
   睡眠期间可在另一台机器修改共享卷。唤醒后应使已观察范围变脏并进行
   有界身份/目录校准；不得把睡前 event receipt 当作覆盖屏障。重复一次
   无变化的睡眠，以及有前台高负载但没有睡眠的情况，检查不会因普通
   调度延迟持续触发 Wake。保持焦点/滚动，记录实际系统唤醒证据。
6. **网络卷（B08/B22）。** 从 owner 已授权并挂载的 SMB/AFP/NFS 卷中选择
   Local Root（不在本步骤新增连接政策或凭证来源），在另一台机器改名/
   删除/重建文件并短暂断开再恢复卷。应采用预算化校准，保持陈旧范围和
   Unknown 资格，不声称 FSEvents 屏障；缺失/含混父路径错误不得作为叶
   删除证明。CR-3 已批准并实现：应持续显示“Network volume: checking for
   changes periodically. Live updates are unavailable.”，状态资格仍为
   Unknown/NotQualified。等待至少三轮校准，在 Observed、独立 Status 和重连
   后的 Complete 快照中都须保留说明，不用未知卷的普通 EOF 升级源资格。
   对 SMB、AFP、NFS 各自记录实际测试的挂载/系统 cohort；未挂载、未执行的
   类型保持未验收，不能用 fake locality 测试代替。
   另外在可复现的 watcher 不可用环境中验证“Live updates are unavailable.
   Checking for changes periodically.”：后台校准不重启 watcher；下一次
   明确打开/激活 Root 才重试，成功启动后去掉原因。运行中失效也应退回同一
   有界校准状态。注明真实故障与测试注入的区别；若没有实际故障触发条件，
   此项保持待验收，不将注入结果当成真实故障证明。
7. **vault 与退役（B11 Local）。** Local 观察期间锁定 vault；普通校准仍
   应运行，状态为 NoCredential，不触发凭证表单或新获取。Local 没有远程
   credential Generation，不能冒充验证其自然到期/撤销；有限 Local Slice
   deadline 和 owner/document/Root 停止分别验证。关闭 Root、重载 WebView、
   关闭 Window 后，晚提示不得写入新 owner；未实际退出的 watcher/目录流
   仍保留原预算，最终实际释放。独立 Session/Run 继续遵原生命期。
8. **超大目录与外观（B31/B20）。** 超过 10,000 项目录持续前向翻页，确认
   至少达到旧基线 5,000 个不同可见条目；每次只投影当前有界窗口，不要求
   同时显示 5,000 行。策略截断必须明确，不能显示空目录或完整快照。检查
   retained directory stream 在暂停/续列和关闭时的 FD 支付/释放；参考库层
   B31 日志和计数分配器报告，不能把它们当实际 App RSS。用两个原生 Window、
   system/light/dark、400×270 与较大窗口重复展开、键盘、焦点和滚动检查；
   root 身份失效时允许有说明地失效，不要求保留不可用引用。

性能复现命令和协调者于 2026-10-31 提供的沙箱外测试环境记录见 Architecture
的 Local D8 子节：原有三项应用适配器测试和两项 Driver 测试通过，真实
FSEvents 写入到核心 sink 的 p95 为 58.116 ms（n=30，Channel 前）。这不是
native 应用验收，也没有测量完整 UI 延迟或批准真实网络卷 cohort。新增的
CR-3 激活恢复测试仍需独立运行；owner 应分别记录 UI 延迟及原生应用资源。

## Storage Browser WP9 — S3 owner smoke pending

This is a checklist, **not native acceptance**. Rust/loopback tests exercise the
real core, NativeHttp and credential adapter with synthetic service/credential
fixtures (B11/B15/B16/B24); they do not qualify an AWS account, compatible
provider or the App/Worker pair. Record the exact commit, macOS version, build
selection and pair identity when the owner performs this workflow. WP-F's
candidate defaults to the Local/S3 Browser with both variables absent; explicit
`PRISENA_STORAGE_BROWSER=1` also runs WP9 on the existing protocol opt-in path.
Use `PRISENA_STORAGE_BROWSER=0` for the legacy fallback; presence of
`PRISENA_STORAGE_BROWSER_LEGACY` overrides either Browser mode. The candidate's
[merge/default-native gates](research/storage-browser-default-path-gates-20261103.md)
remain open.

Use disposable S3 data and a controlled test endpoint whose server log counts
actual LIST requests/attempts and can delay a response or return 429/503 with
Retry-After. Use synthetic saved credentials in an isolated master-password
vault when checking lock; anonymous access cannot test vault gating. Do not
publish credential/signature headers in acceptance evidence. Compatible HTTP
test endpoints must echo `EncodingType=url`; their unknown ordering does not
qualify the AWS StartAfter range profile. For ordered-range native acceptance,
use a disposable general bucket in the selected AWS profile separately.

1. Open a visible window in a large disposable prefix, leave other directories
   expanded, and let several budget intervals pass without manually refreshing.
   Modify names/metadata inside the observed window. Verify bounded updates,
   stable focus/scroll/keyboard access, and honest partial/range coverage.
   Record server LIST counts with one and then multiple interested windows.
   Expect a fair window-scaled sweep: background uses at most three of the
   four adopted Binding acquisition slots per minute, so more windows take
   multiple quota turns. Delayed windows retain queue age; explicit mounted
   Next remains usable after a full background turn. Repeat with 6–8 windows;
   do not infer a freshness SLA from the adopted 30/60/120 s cadence.
   Browse forward, allow a background refresh, then advance past the cached
   native page; require the original forward traversal to continue rather than
   restarting the directory or substituting the refresh token (B16/B20).
2. After a successful observation, lock the vault in Connections. The next
   operation requiring saved credentials must retain rows with paused
   CredentialUnavailable Status. Keep the view open through several intervals:
   no repeated sheet or background LIST may follow a denied acquisition.
   Explicit expansion/Next through the valid mounted lease remains available.
   Unlock explicitly through the native sheet; the unlock hint resumes eligible work
   under quota without another browsing gesture. Repeat after deliberately
   suppressing a recovery notification: budgeted fallback may recover later.
   A lost hint is not proof that the service or permission has recovered (B11/B15).
3. Delay an already dispatched LIST. Lock the vault, then release the response:
   the result may complete under its frozen S3 rule. Repeat with credentials
   naturally expiring while the response is held: later dispatch/retry must
   fail, without retroactively recalling that dispatch. Repeat separately with
   explicit previous-Revision revoke: the delayed result must not appear. Edit
   access/scope in a separate run; require Rebinding/AwaitingActivation and no
   new HTTP until an in-Root gesture, while an old Session keeps its original
   Binding until independently revoked (B11/B24/B29).
4. Delay connection establishment, then delay only LIST response headers/body
   after establishment. Verify a bounded EndpointUnavailable failure for the
   connector deadline, while a LIST may outlast the connect allowance within
   its own request/Slice deadline. Close the Root during the delay and use a
   second native Window: controls remain responsive and late rows do not
   populate a retired observation (B12/B23).
5. Return three consecutive 503/429 responses. Verify Throttled/backoff Status,
   bounded attempts and a paused endpoint; another Connection must remain
   usable. Restore the endpoint without emitting a recovery notification and
   verify one eligible recovery probe followed by normal scheduling. Test
   `Retry-After: 1`, a valid future HTTP date, an invalid header and a value
   exceeding the adopted 60 s cap. Server timestamps must show bounded waits;
   neither the header nor retries may extend the Slice. Revoke/close during a
   retry wait and require no further attempt. Return 403 then restore permission
   without notification: the independent low-frequency recheck can recover.
   Return 401 separately: authentication remains paused, with an explicit
   credential/retry action; do not claim automatic knowledge of recovery (B15).
6. Exercise long names, invalid encoded names/raw non-UTF-8, malformed or
   oversized/chunked responses, and a 500-entry native page consumed as ten
   50-row UI windows. Require bounded refusal/omission reporting, complete raw
   identity for representable names and real request counts. A compatible
   endpoint with unknown order must disclose that later windows lack automatic
   range recalibration; missing encoding echo must not silently alter names
   or appear as an empty qualified directory (B16).

Record failures and service/profile limitations separately from completed
checks. D8 values are “已按 owner 授权委托采纳（2026-10-31），可由测量修正”; owner native B20 and S3 service
qualification remain pending until this workflow is actually executed.

## SFTP and FTPS Storage Access acceptance

Build `build-configs/loopback-development.json` with a disposable macOS app
identifier. From the current repository root, extract the pinned
[session-long OpenSSH fixture](../spikes/storage-browser-sftp/README.md#archived-session-long-server-for-the-owner-smoke)
into a temporary directory. Reserve its fixed container, volume and image
names for this run.

```sh
ssh_fixture="$(mktemp -d)"
git archive 71f2d41a173ad21a4ddeb5007a9e8af71e400bbb spikes/storage-browser-sftp |
  tar -xf - -C "$ssh_fixture"
ssh_fixture="$ssh_fixture/spikes/storage-browser-sftp"
ssh_fixture_container=""
if [ -z "$(docker ps -aq --filter 'name=^/prisena-sftp-owner$')" ] &&
   [ -z "$(docker volume ls -q --filter 'name=^prisena-sftp-owner-data$')" ] &&
   ! docker image inspect prisena-sftp-owner:openssh-10.3p1 >/dev/null 2>&1 &&
   "$ssh_fixture/serve.sh" up --port 2222 &&
   ssh_fixture_container="$(docker inspect --format '{{.Id}}' prisena-sftp-owner)"; then
  docker exec -i --user browse "$ssh_fixture_container" sh -c \
    'mkdir -p /data/capture && cat > /data/capture/demo.parquet' \
    < test-data/prisena-demo.parquet
fi
```

Use the generated OpenSSH fixture password from `work/client/password` in
that directory. Tear down the fixture after the native run using the
container ID recorded by its successful start.

```sh
if [ -n "${ssh_fixture_container:-}" ] &&
   [ "$(docker inspect --format '{{.Id}}' prisena-sftp-owner 2>/dev/null)" = "$ssh_fixture_container" ]; then
  "$ssh_fixture/serve.sh" down --remove-image
fi
```

For FTPS, set `PRISENA_FTP_FIXTURE_RUN_ID` to a unique disposable run name
and run `python3 -I spikes/storage-browser-ftp/harness/run.py up --driver storage-access`.
It serves the same file as `/parquet-copy/demo.parquet`. Use its explicit
ProFTPD endpoint and the password file from the run's configuration. Run
`python3 -I spikes/storage-browser-ftp/harness/run.py down --remove-images`
with the same FTPS run name at teardown.
[FTPS harness](../spikes/storage-browser-ftp/README.md#host-storage-access)

1. Save a Connection and the fixture's literal directory as a Mount. Store
   the fixture credentials in the native Vault. Run Check Path and verify
   first contact stops at the server's identity. Compare the full fingerprint
   in the native review with the one obtained from the fixture separately.
2. With the selectable facts focused, press Return once. The sheet closes
   and review is still required. Reopen the sheet and repeat with Escape.
   Reopen, compare the fingerprint and use the explicit Trust button.
3. Check the directory and connect its Explorer Root. Open Copy on
   `demo.parquet` and verify the copy kind and SHA-256 Revision. Lock the
   Vault, close the Root and stop the fixture. Confirm the server's
   loopback port refuses a new connection.
4. On the original File Tab, fetch the next Preview window, open the
   first `trip_id` data Page's detail and Bytes, and execute a new SQL run
   with `SELECT COUNT(*) AS trips, SUM(trip_distance) AS miles FROM data`.
   The published copy remains readable. Copy Again requires current
   Mount authority.

### Combined result on 2026-11-25

Computer Use exercised the paired debug build from
`7053f0f538f536f4e0e9305025bbc1964b36e54d` on macOS 27.0.1 (26A434) arm64.
The Host SHA-256 was
`ecd98cb24772f28fd2b2152792abc60aa76afec4847a993fd0bb48dd827448aa`.
The bundled Worker used build ID `2f8f2c329e303e15` and SHA-256
`10c9680378b9391fa360a04dd8a146b317603a2a79b862630ddff7ecebf718f3`.
The two saved Mounts used stock OpenSSH 10.3p1 on port 63703 and explicit
ProFTPD 1.3.9c on port 2124. The host-key and leaf-certificate fingerprints
matched the fixtures' independently obtained values.

| Check | SFTP | FTPS |
| --- | --- | --- |
| First contact | The locked Vault paused Explorer. After unlock, Check Path stopped at the host key before sending the user name or credential. | Check Path observed the leaf with the Vault locked and stopped before sending the user name or password. |
| Native review | One Return with the facts focused closed the sheet. Escape canceled the repeated review. The explicit button recorded the matching key. | One Return with the facts focused closed the sheet. Escape canceled the repeated review. The explicit button recorded the matching leaf. |
| Vault and path | Check Path reported a directory after trust. With the Vault locked, Copy Again opened the native unlock sheet. Canceling left the Vault locked and preserved the original copy. | Check Path prompted for unlock after trust. Canceling kept the Vault locked. After unlock, the server reported one name with authenticated completion. |
| Copy and offline reads | The published SFTP copy remained open after Root close and after TCP port 63703 refused connections. | The published FTPS copy reported an exact transfer length. It remained open after Root close and after TCP port 2124 refused connections. Copy Again refused the detached Root. |

Both copies were 346,300 bytes and showed Revision
`sha256:78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
With the servers stopped and the Vault locked, each Preview fetched
rows 50–99 of 6,000 from that Revision. Each Page #1 showed 128 values and
opened its 140 bytes in the Hex and ASCII view. Both SQL runs returned
6,000 and 271,740. The exact isolated application quit at the end.

Moving Cancel to the default position alone left the SFTP sheet open on the
first Return when the selectable facts had focus. The shared AppKit handler
delivers that key to the active sheet that owns the event, and the completion
removes the handler.

The window-targeted revision `354a8f4c8fed83153f6fb0b3afe1293106f16a3c` used
the same bundled Worker with Host SHA-256
`c26e06b4371c831087f8cdb6b26ef3dd01a01a3fdf57ce3a67665b02d33a10fb`.
Computer Use repeated both keys with the facts focused, using a new SFTP
Connection on port 50554 and a changed FTPS leaf on port 2124. Both keys
preserved the old FTPS pin. Explicit replacement of the independently
matched leaf restored authenticated listing. Open Copy published both
files. With the Vault locked, both Roots closed and both ports refusing
TCP, new Preview windows and SQL runs matched the earlier offline results.

The stock container runs used
`3509835c908a6e08a5291583163f2638311030b5`, which has the same Storage
Access and Core sources as the native build above. The three OpenSSH
scenarios passed, including changed-key refusal, Vault Lock, capture
revocation and quota release. All six FTPS browse and Path Check profiles
and all seven capture profiles passed across vsftpd 3.0.5, Pure-FTPd 1.0.54
and ProFTPD 1.3.9c. The FTPS cases included changed-pin refusal, implicit
and explicit TLS, and capture from the opt-in Pure-FTPd no-SIZE fixture.
Both harnesses verified cleanup of their owned containers.
[SFTP harness](../spikes/storage-browser-sftp/README.md#host-storage-access) ·
[FTPS harness](../spikes/storage-browser-ftp/README.md#host-storage-access) ·
[Connection lifetime assessment](STORAGE_BROWSER.md#sftp-and-ftps-connection-lifetime) ·
[#1248](https://github.com/prisena/prisena/issues/1248)

## SFTP Connections WP10b — owner smoke pending

This is a checklist, **not native acceptance**. Rust tests cover the settings
migrations, PSSH envelope, trust transitions and application browsing over the
WP10a scripted transport and a fake vault; Bun tests cover the form, trust
panel and check presentation; the Browser Mock preview (`?storageBrowser=mock`)
renders them without native sheets, vault or SSH. None of these qualifies the
App/Worker pair, a real server or the native sheets. Record the exact commit,
macOS version, build selection and pair identity. Run a fresh process with
`PRISENA_STORAGE_BROWSER=1 bun run dev` and no `PRISENA_STORAGE_BROWSER_LEGACY`.

Use a disposable OpenSSH server you control (for example the WP10a container
harness under `spikes/storage-browser-sftp/`), a disposable account with a
synthetic Ed25519 key (one passphrase-protected copy) and a synthetic password,
and an isolated master-password vault. Read the server's host-key fingerprint
out of band (`ssh-keygen -lf` on its public host key) before starting. Never
publish keys, passwords or vault files in evidence.

Expected results below are the sentences the app shows (English catalog).

1. **Legacy path (owner-accepted read-only rows).** Without the opt-in
   variable, confirm Connections offers no SFTP protocol. A saved SFTP
   Connection (from an opt-in run, or imported from a portable file) is shown
   with **SFTP needs the Storage Browser**; Check Connection, Edit Access,
   Rename, Revoke Previous Revisions, Delete Connection, Add Path, Edit,
   Forget Path, Check Path, Open in This Window, Open in New Window and every
   trust control are disabled. Export, import and reset still work; an
   imported SFTP row stays read-only and has no trusted key.
2. **Credential import.** With the opt-in, create an SFTP Connection with the
   private-key method. The native sheet first names `Server: host:port`, then
   the user under "from this Connection's settings". Choose the protected key,
   enter a wrong passphrase (expect "The passphrase does not unlock this key.
   Nothing was saved."), then the right one. Choose an RSA key (expect "This
   key is not accepted. Use an Ed25519 or ECDSA OpenSSH private key; …"), a
   symbolic link and a file over 16 KiB (expect "Choose a regular key file of
   at most 16 KiB; links, folders and other files are not accepted."). A key
   file modified while it is read cannot be produced by hand; unit tests cover
   that refusal. Try a host `sftp.example.test:22` and a user starting with
   `-`: the form refuses both before any sheet. Edit Access to the password
   method and enter the password in its sheet. Confirm the WebView never shows
   a path, key text or secret field, and that Check Connection says "Checked on
   this Mac only: … Prisena did not connect to the server; use Check Path to
   reach it."
3. **First contact (B14).** Add a Mount and choose Check Path. Expect "The
   check stopped at the host key, before any user name or credential was
   sent. Review the key above.", the trust panel showing **Confirm the
   server's key** with host:port, algorithm and the `SHA256:` fingerprint, and
   the server log showing a key exchange but no authentication attempt.
   Compare the fingerprint, choose **Verify fingerprint…**, check that the
   native sheet shows the server and key facts first and the Connection name
   and user only below them, press Return (expect "Nothing was trusted.
   Connections stay stopped."), then confirm with the button (expect "The host
   key is trusted. Open folders reconnect with it on your next action."). The
   earlier host-key result disappears. Check Path again: "The path is a
   directory, as the server reported." with "Checked with one LSTAT of the path
   in its parent." and the limits sentence. Dismissing a first contact instead
   also retires that result.
4. **Check Path outcomes.** Mount, in turn, a regular file ("The path is a
   file, not a directory."), a symbolic link to a directory ("The path is a
   symbolic link. The server follows it when listing; Prisena does not check
   where it points." — that the Mount then lists the target is an inference,
   not a harness scenario), a missing path ("The server did not confirm this
   path. NO_SUCH_FILE in SFTP v3 also means …"), an unreadable path ("The
   server refused to describe this path for this user.") and `/` ("Checked by
   opening / and reading one batch of names."). Edit a Mount's path after a
   check: the old result is no longer shown. Start a Check Path and press Back
   before it ends: the sidebar's actions are enabled again once it settles.
5. **Browse.** Open the Mount; the Explorer shows **SFTP**, and the summary
   says "each refresh signs in again · same-name replacements are not detected
   · files open as a temporary copy on this Mac (up to 512 MiB)" (the last part
   replaced "opening files is not available yet" with WP12g). Expand folders,
   page a large directory, change names on the server and watch the budgeted
   refresh (no faster than the adopted 60 s visible cadence). File rows offer
   no plain Open; `.parquet` rows offer **Open Copy**, which the
   [SFTP/FTPS Open Copy](#sftpftps-open-copy-wp12--owner-smoke-pending)
   checklist covers.
6. **Connection-attempt budget (owner-accepted).** Count connection attempts
   in the server log: at most 4 per Connection per minute, first contacts,
   changed keys and failed connections included, with background work never
   taking the last one. Exhaust them with repeated Check Path and refreshes:
   Check Path says "This Connection has used its 4 connection attempts for
   this minute; …", and a paused folder says "Paused: a limit was reached."
   with "Each Connection makes at most 4 connection attempts per minute: …"
   as its description. After the minute a refresh continues.
7. **Changed key (B14).** Replace the server's host key. The next refresh or
   gesture must stop without authenticating; the Explorer says "Paused: the
   server's host key needs review in Connections." and never that the
   identity changed; the panel shows **Host key changed** with the trusted and
   presented fingerprints side by side, and further gestures, refreshes and
   time passing must not reconnect. Dismiss once (expect "Dismissed without
   trusting. The next connection checks the server's key again."; the next
   gesture connects and stops again), then **Compare and replace…** in the
   native sheet; the Root shows "Configuration changed. Reconnects when you
   next browse here." and reconnects only on the next gesture. An OpenSSH host
   certificate cannot be presented to this client: it announces no
   certificate algorithms (`driver/sftp/transport.rs`), so sshd falls back to
   a plain host key; unit tests cover the certificate refusal.
8. **Trust across edits, Windows and Macs.** Edit Access keeping host and
   port: the trusted key, its epoch and Last match stay. Edit Access to
   another port: the Connection starts untrusted. Export portable settings,
   import them (or restore on another Mac): every SFTP Connection must confirm
   its key again. With two Windows open, confirm or dismiss in one and watch
   the other's Connections view follow. After an Edit Access, **Revoke
   Previous Revisions** reports "Revoked {count} previous Connection
   Revisions." and open Roots rebind.
9. **Vault lock.** While browsing, lock the vault: the next SFTP operation,
   including an explicit gesture, pauses as "Paused: credentials are
   unavailable (the vault is locked or the credential is missing)." (the
   shared wording since the WP11b review) with rows kept, no sheet and no
   "Refresh to try again."; its description says "Unlock the credential vault
   in Connections, or enter the credential again there if it is missing;
   refreshing until then is refused.", and **Open Connections**
   shows the Connections view. Unlock there and confirm work resumes without a
   new gesture.
10. **Disconnect recovery (owner-accepted backoff).** Stop the server or drop
    its port: expect "Paused: the server is unavailable." with rows kept, and
    retries no sooner than 60, 120, 240 s … (capped at 30 minutes) after
    consecutive failures; restore it and confirm recovery without a gesture,
    after which the wait starts from the floor again.
11. **Presentation.** Check the Connections form, trust panel and check result
    and the Explorer in system, light and dark appearance, in the 400×270
    minimum window, and by keyboard only (visible focus, labels, Return/Escape
    in the native sheets, VoiceOver names for the trust facts).

Record failures and server limitations separately. The backoff, the
connection-attempt budget and the read-only legacy rows are owner-accepted
(2026-10-31, #912); the other D8 values are “已按 owner 授权委托采纳（2026-10-31），可由测量修正”. Native
SFTP acceptance remains pending until this workflow is actually executed.

## FTPS Connections WP11b — owner smoke pending

This is a checklist, **not native acceptance**. Rust tests cover the settings
migrations, the PFTP envelope, certificate trust transitions, the verifier's
control and data roles, the opt-in gates and application browsing over the
WP11a scripted FTPS server on loopback with a fake vault; Bun tests cover the
forms, certificate panel, check presentation and Explorer wording; the
container harness covers the certificate seam and the MLST probe against real
servers; the Browser Mock preview (`?storageBrowser=mock`) renders the UI
without native sheets, vault or TLS. None of these qualifies the App/Worker
pair, a real server through the app or the native sheets. Record the exact
commit, macOS version, build selection and pair identity. Run a fresh process
with `PRISENA_STORAGE_BROWSER=1 bun run dev` and no
`PRISENA_STORAGE_BROWSER_LEGACY`.

Servers: the WP11a container cohort. From `spikes/storage-browser-ftp/`, run
`python3 -I harness/run.py up` (Docker required; it builds the images, seeds
`/small`, `/skips`, `/locked`, `/n100k` and `/n1m`, generates a throwaway PKI
and password and publishes every port on 127.0.0.1 only; about 15 s once the
images exist, of which seeding is about 10 s) and `python3 -I harness/run.py
down` afterwards (it deletes the password and PKI). The user is `spike`; the
password is in `work/secrets/ftp_pass`, and every `up` generates a new one;
the server certificate's SHA-256 is in `work/tls/leaf.sha256` (lowercase hex
without colons, the same digest the app shows as uppercase pairs joined by
`:`). Ports: ProFTPD explicit 2124 and implicit 2991, Pure-FTPd explicit 2122
(listing limit 2000) and 2123 (raised limit), vsftpd explicit 2121 (no MLSD)
and its TLS-disabled listener 2125. Use host `127.0.0.1` and an isolated
master-password vault. Never publish the password or vault files in evidence.

Server-side evidence: ProFTPD records every command it handled, one line
each, in `/var/log/proftpd/commands.log` (explicit) and
`/var/log/proftpd/commands-implicit.log` (implicit; created by its first
session), with `PASS` logged as `PASS (hidden)`, and its TLS handshakes in
`/var/log/proftpd/tls.log` and `/var/log/proftpd/tls-implicit.log`. Read them
with, for example, `docker exec prisena-ftp-spike-proftpd cat
/var/log/proftpd/commands.log`. A handshake that fails inside `AUTH TLS`
logs no command line at all.

Each Connection makes at most 4 connection attempts per minute, a first
contact included; a Check Path that is refused before connecting (a
certificate awaiting review, a missing password) makes none. The steps below
say where to wait for the next minute.

Expected results below are the sentences the app shows (English catalog).

1. **Legacy path (read-only rows, the owner's SFTP rule).** Without the opt-in
   variable, confirm Connections offers no FTPS protocol. A saved FTPS
   Connection (from an opt-in run, or imported from a portable file) is shown
   with **FTPS needs the Storage Browser** ("This build's FTPS support runs
   only in the opt-in Storage Browser (PRISENA_STORAGE_BROWSER=1). …");
   **Check Connection**, **Edit Access**, **Rename**, **Revoke Previous
   Revisions**, **Delete Connection**, **Add Path**, **Edit**, **Forget
   Path**, **Check Path**, **Open in This Window**, **Open in New Window** and
   every certificate control are disabled. Export, import and reset still
   work; an imported FTPS row stays read-only and has no trusted certificate.
2. **Password entry.** With the opt-in, create an FTPS Connection to ProFTPD
   (explicit, `127.0.0.1`, port 2124, user `spike`). Switching the TLS mode to
   Implicit moves an untouched port from 21 to 990 and back. The user
   `anonymous` is refused before any sheet ("Anonymous FTP is not supported:
   the user names anonymous and ftp are refused. Use an account with its own
   password."). A host `ftp.example.test:21` is refused with "Enter a host
   name of letters, digits, '.', '-' or '_' (labels of 1–63 characters that
   neither start nor end with '-', the last one not all digits), an IPv4
   address, or an IPv6 address without brackets, up to 253 characters and
   without a port; …". A name `Exports ` (trailing space) is refused with
   "Enter a name of 1–256 UTF-8 bytes without leading or trailing spaces, and
   without control characters, …". Save: the native sheet first names
   `Server: 127.0.0.1:2124` and `TLS: Explicit FTPS (AUTH TLS on the control
   port)`, then the user under "from this Connection's settings". A password
   containing a line break cannot be typed into the secure field, so that
   refusal ("This password contains a line break or NUL character, which FTP
   cannot send. Nothing was saved.") is covered by unit tests. Enter the
   password from `ftp_pass`. Confirm the WebView never shows the password, and
   that Check Connection says "Checked on this Mac only: the vault's password
   for this Connection decodes. Prisena did not connect to the server; use
   Check Path to reach it."
3. **First contact (B14).** Add a Mount `/skips` (**Add Path**) and choose
   **Check Path** (attempt 1 of the minute). Expect "The check stopped at the
   control connection's certificate, before the user name or password was
   sent. Review the certificate above.", and the panel showing **Confirm the
   server's certificate** with the server, TLS mode, the SHA-256 fingerprint
   (compare it with `leaf.sha256`), subject, issuer, names and validity. On the
   server, `commands.log` has no line for this connection (in particular no
   `USER` or `PASS`), and `tls.log` ends with "TLS/TLS-C negotiation failed on
   control channel". Choose **Verify certificate…**: the native sheet shows
   the server, TLS mode and fingerprint first, the certificate's own fields
   below them, and the Connection name and user last under "From this
   Connection's settings (not verified)"; its guidance says "Before checking
   this certificate, Prisena sent AUTH TLS and the TLS ClientHello, and with
   TLS 1.3 possibly a compatibility ChangeCipherSpec; it then closed the
   connection, without guaranteeing a TLS alert. No user name or password is
   sent until you trust a certificate." Press Return (expect "Nothing was
   trusted. Connections stay stopped."), open it again and press Escape
   (the same sentence), then open it again and confirm with **Trust
   Certificate** (expect "The certificate is trusted. Open folders reconnect
   with it on your next action."). The earlier certificate result
   disappears. **Check Path** again (attempt 2): "The server listed this path
   as a directory." with "Its listing of {count} names ended with an
   authenticated end (TLS close_notify on the data connection, then a 226 or
   250 reply): this is what the server reported." ({count} is what ProFTPD
   lists; it silently hides the `secret-` file, which is why the result says
   server-reported) and the FTP limits sentence ("No file content was read.
   FTP paths are strings the server resolves: …"). Now `commands.log` shows
   `AUTH TLS 234`, `PBSZ 0 200`, `PROT P 200`, `USER spike 331`,
   `PASS (hidden) 230`, `FEAT 211`, `MLST /skips 250`, `EPSV 229` and
   `MLSD /skips 226`, so the log does record a sign-in when one happens.
4. **Check Path outcomes.** **Edit** the Mount's path and check, in turn:
   `/nope` (attempt 3: "The server refused to type or list this path (550).
   FTP answers 550 for a missing path and a refused one alike, so nothing is
   proven.") and `/skips/visible.parquet` (attempt 4: "MLST names this path as
   a file, not a directory, so it was not listed."). Wait for the next
   minute, then check `/small/link-to-subdir` ("MLST names this path as a
   symbolic link: the server reports links its own way, and Prisena does not
   verify where it points. It was not listed."), `/locked` (a directory the
   user cannot read: the 550 sentence above) and `/n100k` ("Only the first 501
   names were read; more names followed them."). For the fourth attempt of
   that minute, run `docker pause prisena-ftp-spike-proftpd`, choose **Check
   Path** and press Back while it runs (it waits up to 15 s for the paused
   server): the sidebar's actions are enabled again once the check settles
   ("The server could not be reached, or answered with a temporary (4xx)
   reply. Try again later." when you return to the Connection); then `docker
   unpause prisena-ftp-spike-proftpd`. Editing a Mount's path after a check
   hides the old result. On new Connections: vsftpd explicit port 2121 ("This
   server offers no MLSD machine listing. Prisena never parses LIST output, so
   the server cannot be browsed in this version.", after its own first contact
   and confirmation) and the vsftpd TLS-disabled port 2125 ("The server
   refused AUTH TLS. Prisena sent only AUTH TLS and never falls back to
   plaintext; no user name or password left this Mac."). A server that
   refuses `PROT P`, an interrupted listing, a data connection with another
   certificate, a certificate without proof of key and an unusable
   certificate are not in the cohort; Rust tests cover them.
5. **Browse.** In a new minute, open the ProFTPD `/skips` Mount (**Open in
   This Window**); the Explorer shows **FTPS**, and the summary includes
   "mirrors what the server last reported", "each refresh opens a new TLS
   connection and signs in again", "same-name replacements are not detected"
   and "files open as a temporary copy on this Mac (up to 512 MiB)" (before
   WP12g: "opening files is not available yet"). Add a name through the fixture
   volume (`docker run --rm -v prisena-ftp-spike-fixtures:/srv/ftp alpine:3.24
   touch /srv/ftp/skips/added.csv`) and watch it appear at a budgeted refresh,
   no faster than the adopted 60 s visible cadence. File rows offer no plain
   Open; `.parquet` rows offer **Open Copy** (see
   [SFTP/FTPS Open Copy](#sftpftps-open-copy-wp12--owner-smoke-pending)).
   Open the Pure-FTPd port 2122
   `/n100k` on a new Connection: after its first contact and confirmation the
   listing ends with "Showing {count} items. The server said it truncated this
   listing even though it ended normally (226); names beyond its limit are not
   shown. Listing again starts over."
6. **Connection-attempt budget (the owner's SFTP rule).** In one minute,
   choose **Check Path** five times on the trusted ProFTPD Connection: the
   fifth says "This Connection has used its 4 connection attempts for this
   minute; first contacts, certificate changes and failed connections count
   too. Try again after the minute." and `commands.log` shows no new
   connection for it. Refresh its open folder in that minute: "Paused: a
   limit was reached." with "Each Connection makes at most 4 connection
   attempts per minute: refresh after that minute or wait for a later
   automatic check. Other limits clear when capacity frees up." After the
   minute a refresh continues. Background calibration never takes the last
   attempt of a minute.
7. **Changed certificate (B14).** With the trusted ProFTPD Connection's
   `/skips` folder open, run `python3 -I harness/run.py down` and `up` again
   (about 15 s: a new PKI and a new password at the same ports). The next
   refresh or gesture stops before `USER`/`PASS` (no new `USER` line in
   `commands.log`); the Explorer says "Paused: the server's certificate could
   not be verified; review it in Connections." and never that the certificate
   changed; the panel shows **Certificate changed** with the trusted and the
   presented certificate side by side, and further gestures, refreshes and
   time passing do not reconnect (Check Path: "A certificate awaits review,
   so the server was not contacted. Review it above."). **Dismiss** once
   (expect "Dismissed without trusting. The next connection checks the
   server's certificate again."; the next gesture connects and stops again),
   then **Compare and replace…**: the native sheet shows both fingerprints
   first; Return and Escape cancel; **Replace Trusted Certificate** trusts the
   new one, and the Root shows "Configuration changed. Reconnects when you
   next browse here." Because `up` generated a new password, use **Edit
   Access** with the same host and port to enter the new `ftp_pass` (the
   trusted certificate stays); the next gesture then lists the folder.
8. **Trust across edits, Windows and Macs.** Edit Access keeping host and
   port: the trusted certificate and its **Confirmed** time stay (the trust
   epoch is not shown). Edit Access to another port: the Connection starts
   untrusted. Export portable settings and import them (or restore on another
   Mac): every FTPS Connection has neither a trusted certificate nor a
   password. **Check Path** shows the server's certificate without asking to
   unlock the vault (a first contact reads no password); after **Trust
   Certificate**, **Check Path** says "This Connection has no usable password.
   Use Edit Access to enter it."; after **Edit Access** it lists the path.
   With two Windows open, confirm or dismiss in one and watch the other's
   Connections view follow. After an Edit Access, **Revoke Previous
   Revisions** reports "Revoked {count} previous Connection Revisions." and
   open Roots rebind.
9. **Implicit FTPS.** Create a Connection to ProFTPD implicit (port 2991,
   Implicit) and **Check Path**: `commands-implicit.log` gets no line,
   `tls-implicit.log` ends with "implicit SSL/TLS negotiation failed on
   control channel", and the native sheet's guidance says "Before checking
   this certificate, Prisena sent the TLS ClientHello, and with TLS 1.3
   possibly a compatibility ChangeCipherSpec; it then closed the connection,
   without guaranteeing a TLS alert. No user name or password is sent until
   you trust a certificate." After confirmation browsing works and
   `commands-implicit.log` shows `USER spike 331` and `PASS (hidden) 230`.
10. **Vault lock.** While browsing a trusted Connection, lock the vault: the
    next FTPS operation, including an explicit gesture, pauses as "Paused:
    credentials are unavailable (the vault is locked or the credential is
    missing)." with rows kept, no sheet and no "Refresh to try again."; its
    description says "Unlock the credential vault in Connections, or enter the
    credential again there if it is missing; refreshing until then is
    refused.", and **Open Connections** shows the Connections view. With the
    vault still locked, **Check Path** on a Connection without a trusted
    certificate (for example a new one to Pure-FTPd port 2123) opens no unlock
    sheet and stops at the certificate. Unlock and confirm the paused work
    resumes without a new gesture.
11. **Disconnect recovery (the owner's SFTP backoff rule).** Stop the
    ProFTPD container (`docker stop prisena-ftp-spike-proftpd`): expect
    "Paused: the server is unavailable." with rows kept, and retries no sooner
    than 60, 120, 240 s … (capped at 30 minutes) after consecutive failures;
    `docker start` it and confirm recovery without a gesture, after which the
    wait starts from the floor again.
12. **Presentation.** Check the Connections form, certificate panel and check
    result and the Explorer in system, light and dark appearance, in the
    400×270 minimum window with the bottom panel closed (with it open the
    sidebar is compressed to its footer, a general workbench behavior outside
    this WP), and by keyboard only (visible focus, labels, VoiceOver names for
    the certificate facts). In the FTPS certificate sheet and the SFTP
    host-key sheet, Return and Escape each close the sheet without trusting,
    and a long subject or name wraps with its continuation indented right of
    the value column, never at a label's position.

Record failures and server limitations separately. Backoff, the
connection-attempt budget and the read-only legacy rows follow the SFTP rules
the owner accepted on 2026-10-31 (#912). Coordinator recommended defaults,
adopted under the owner's delegated authorization (2026-10-31), revisable by measurement: leaf-pin-only trust, local-only trust records,
per-operation acquisition, the local-only Connection Check and refusing the
user names `anonymous` and `ftp`. D8 values, “已按 owner 授权委托采纳（2026-10-31），可由测量修正”: the
calibration floors (60/300/600 s), the one-attempt reserve, the check's 20 s,
two batch steps and 500 + 1 names, two operations per Binding, 256
observations and the 60 s match-hint throttle, the certificate display bounds
(64 KiB, 512 bytes, 16 names), the 4096-byte password, the 4096-byte and
256-component Mount path and the trust epoch range. Native FTPS acceptance
remains pending until this workflow is actually executed.

## SFTP/FTPS Open Copy (WP12) — owner smoke pending

This is a checklist, **not native acceptance**. It covers the owner-native
parts of [ADR-0242](decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)'s
acceptance list: B-R1, B-R2, B-R8, B-R14, B-R16, B-R19, B-R20, B-R23, B-R24,
B-R26 and B-R27 of the
[WP12 research](research/storage-browser-sftp-ftps-reading-20261031.md#10-验收场景与证据类别).
Rust tests cover the capture kernel, store and quota (with a real temporary
store and child-process crash models), both capture transports over scripted
servers, the private `captured_copy` delivery, Parquet copy Sessions against a
local-file oracle, and the accept, dispatch and cancel commands with an
in-process Worker. The SFTP and FTPS container harnesses copied files from
OpenSSH 10.3p1, Pure-FTPd 1.0.54 and ProFTPD 1.3.9c. Bun tests and the Browser
Mock (`?storageBrowser=mock&storageBrowserScenario=openCopy`) cover
presentation only. The
[verification record](research/storage-browser-sftp-ftps-reading-verification-20261101.md)
lists all of it. None of it qualifies the App/Worker pair, the native unlock
sheet, the WKWebView or a real copy through the app. Record the exact commit,
macOS version, build selection and pair identity.

Complete the run-sheet's Preparation even when running this checklist in a
later sitting: it creates `$T`, saves the app defaults and checks the separate
owner-session profile. Start that opt-in profile with the following command
and use it again after step 10's restart; the log is checked in step 4:

```sh
env -u PRISENA_STORAGE_BROWSER_LEGACY PRISENA_STORAGE_BROWSER=1 ./run-dev.sh --config '{"identifier":"app.prisena.owner-session"}' 2>&1 | tee -a "$T/open-copy-dev.log"
```

Steps are tagged as in the run-sheet: **Must** is native only, and an **Extended** part names
the tests or harness records that already cover it; record a skipped one as
"not run, covered by …". Test paths shorten as in the run-sheet's Order of
work (`wb/`, `core/`, `tauri/`).

**Before you start.**

- Blocks 4–5 (or the WP10b and WP11b steps) are done: `owner-session-sftp`
  (127.0.0.1:2222, user `browse`, password method) and the ProFTPD explicit
  Connection on port 2124 trust their servers, and both servers run. Create
  one more FTPS Connection, `owner-session-ftps-pure` (Pure-FTPd, explicit,
  127.0.0.1:2122, user `spike`), and confirm its first contact.
- In the shell that starts the app, `echo "$TMPDIR"` prints a directory under
  `/var/folders/`. The app keeps its copies there; a shared `/tmp` is refused,
  and the log then shows `captured-copy-initialization-unavailable`.
- The startup volume has at least 5 GiB free: step 9 holds about 2 GiB of
  copies beside the 2 GiB free-space floor.
- A Parquet file of 268,452,664 bytes comes from the Parquet crate's ignored
  remote Open measurement (unattended; its first release build takes several
  minutes). Among its fixtures it writes
  `target/m1-remote-open-measurement/fixtures/1mib-pages.parquet`: plain
  Int64 values in 1 MiB Pages, the same bytes on every run. The TPC-H
  generator this step used before was removed with the remote code in
  `0c012f9c1`.

```sh
cargo test --release -p prisena-parquet --locked --lib -- --ignored measure_remote_open_source_bytes
```

**Server files**, from the repository root, after the servers' last `up`
(every FTPS `up` reseeds the fixture volume, so place the FTPS files again
after WP11b step 7's `down` and `up`):

```sh
L=target/m1-remote-open-measurement/fixtures/1mib-pages.parquet
docker exec -u browse prisena-sftp-owner mkdir -p /data/copy/subdir
docker exec -i -u browse prisena-sftp-owner sh -c 'cat > /data/copy/demo.parquet' < test-data/prisena-demo.parquet
docker exec -i -u browse prisena-sftp-owner sh -c 'cat > /data/copy/lineitem.parquet' < "$L"
docker exec -u browse prisena-sftp-owner cp /data/copy/lineitem.parquet /data/copy/lineitem-b.parquet
docker exec -u browse prisena-sftp-owner sh -c 'head -c 536870912 /dev/zero > /data/copy/at-limit.parquet'
docker exec -u browse prisena-sftp-owner sh -c 'head -c 536870913 /dev/zero > /data/copy/over-limit.parquet'
docker exec -u browse prisena-sftp-owner sh -c 'echo note > /data/copy/notes.txt'
docker exec prisena-sftp-owner ls -ln /data/copy
```

```sh
L=target/m1-remote-open-measurement/fixtures/1mib-pages.parquet
V=prisena-ftp-spike-fixtures
docker run --rm -v "$V:/srv/ftp" alpine:3.24 mkdir -p /srv/ftp/copy
docker run --rm -i -v "$V:/srv/ftp" alpine:3.24 sh -c 'cat > /srv/ftp/copy/demo.parquet' < test-data/prisena-demo.parquet
docker run --rm -i -v "$V:/srv/ftp" alpine:3.24 sh -c 'cat > /srv/ftp/copy/lineitem.parquet' < "$L"
docker run --rm -v "$V:/srv/ftp" alpine:3.24 sh -c 'head -c 536870912 /dev/zero > /srv/ftp/copy/at-limit.parquet'
docker run --rm -v "$V:/srv/ftp" alpine:3.24 ls -ln /srv/ftp/copy
```

`at-limit.parquet` is exactly the 512 MiB copy limit and `over-limit.parquet`
one byte more. Both hold zeros, so a copy of `at-limit.parquet` succeeds and
then fails to open as Parquet, which is expected. Add a Mount `/data/copy` to
`owner-session-sftp` and a Mount `/copy` to the ProFTPD and Pure-FTPd
Connections, and open each in its own Window.

**Server logs.** Browsing never opens or retrieves a file, so the file lines
below count copies:

```sh
docker exec prisena-sftp-owner grep -F /data/copy/ /var/log/messages
docker exec prisena-ftp-spike-proftpd grep -F /copy/ /var/log/proftpd/commands.log
```

Browsing adds only `opendir`/`closedir` lines to the SFTP log; each copy adds
one `open "/data/copy/…" flags READ …` and one
`close "/data/copy/…" bytes read N written 0` line. ProFTPD writes each
command with its reply code, so a copy shows as `RETR /copy/… 226`.

**Slowing a server.** Steps 6–10 act while a copy runs, and a loopback copy
runs at about 150 MiB/s. Slow the server first and restore it afterwards; this
changes only the container's CPU share. Choose a value that makes
`at-limit.parquet` take at least 30 s, and record it. The same commands work
for `prisena-ftp-spike-proftpd`.

```sh
docker update --cpus 0.05 prisena-sftp-owner
docker update --cpus "$(docker info --format '{{.NCPU}}')" prisena-sftp-owner
```

**Attempts.** Each Open Copy and each Copy Again signs in once and is one of
its Connection's 4 connection attempts per minute. When one fails with "This
connection has reached its limit of 4 connection attempts per minute. Wait a
minute before trying again.", wait a minute and repeat; B-R18 itself is
covered by `wb/application/sftp_source/tests.rs`
`open_copy_uses_the_last_foreground_attempt_and_reports_an_exhausted_budget`.

Expected results below are the sentences the app shows (English catalog).

1. **Explorer (B-R23). Must.** Each Root's summary includes "files open as a
   temporary copy on this Mac (up to 512 MiB)" beside "same-name replacements
   are not detected" and its sign-in sentence. The `.parquet` rows within the
   limit say "Copies {size} to a temporary file on this Mac, then opens the
   copy" and start a copy from the row action, the context menu's **Open
   Copy**, Enter, double-click and a drag to a Pane (cancel each Opening this
   starts). `over-limit.parquet` says "Larger than the 512 MiB copy limit
   (536,870,913 bytes)", and its menu item, Enter and double-click do nothing;
   `notes.txt` and `subdir` offer no Open. **Pass** when exactly those rows
   offer Open Copy. **Record** a screenshot of each summary and of the
   over-limit row, and the gestures tried. Appearance, now or with Block 6:
   the Explorer rows, an Opening Tab while copying (step 2) and a copy's File
   Tab, Document and Properties, in system, light and dark, at the 400×270
   minimum with the bottom Panel closed, and by keyboard only (visible focus,
   Enter, the menu key, Escape, VoiceOver names for the row action).
   Extended — a host key under review: run `./serve.sh rotate` (from
   `spikes/storage-browser-sftp/`), refresh the SFTP Root until it says "Paused: the server's host key needs review in
   Connections.", choose Open Copy on a kept row, then compare and replace the
   key. Expect "The server’s host key or certificate needs review in
   Connections before a copy can be made.", no unlock sheet and no new `open`
   line; covered by `wb/application/ftps_source/tests.rs`
   `ftps_copy_stops_real_retrieve_and_refuses_late_or_pending_trust_delivery`.
   Not a native step: B-R23's `SameObservedObject` refusal. The Explorer sends
   only the current-name selection, the WebView client refuses another one for
   a copy, and native refuses it on SFTP/FTPS Roots (`wb/application/open.rs`);
   no dedicated test exists. Record "not run (no UI path)".
2. **SFTP copy (B-R1). Must.** Choose Open Copy on `demo.parquet` in the SFTP
   Window. Expect an Opening Tab reading "Copying from 127.0.0.1:2222… {done}
   of {total}", then "Opening copy…", then a File Tab tagged **Copy · SFTP**.
   The server log gains exactly one `open "/data/copy/demo.parquet" flags READ`
   line and one `close "/data/copy/demo.parquet" bytes read 346300 written 0`
   line. The Overview's **Source** block shows Access "Copy · SFTP",
   Provenance "Captured copy (observational)", Copied from
   `sftp://127.0.0.1:2222/data/copy/demo.parquet` and a **Copy Revision**
   `sha256:<hex>`. **Pass** when that hex equals both
   `docker exec prisena-sftp-owner sha256sum /data/copy/demo.parquet` and
   `shasum -a 256 test-data/prisena-demo.parquet`, and the log shows one
   `open`/`close` pair. **Record** the three digests (they are not secrets),
   the two log lines and a screenshot of the Source block. Extended — one
   connection attempt and a `captured_copy` descriptor without credentials for
   the Worker: `tauri/host_open_copy_tests.rs`
   `copy_commands_accept_dispatch_and_deliver_the_captured_scope_in_order`;
   the SFTP harness record `capture-ok`.
3. **FTPS copies (B-R2). Must.** Open Copy `demo.parquet` on the ProFTPD
   Root, then on the Pure-FTPd Root. Expect the same flow and a File Tab
   tagged **Copy · FTPS**, Copied from `ftps://127.0.0.1:2124/copy/demo.parquet`
   (2122 for Pure-FTPd), the same Copy Revision as step 2, Length basis
   "Length the server stated before the transfer (exact)" and a Modification
   precision as the server's `MLST` stated it. ProFTPD's `commands.log` shows
   for this copy one sign-in (`USER spike 331`, `PASS (hidden) 230`), `FEAT`,
   `TYPE I 200`, `MLST /copy/demo.parquet 250`, `SIZE /copy/demo.parquet 213`,
   one `EPSV 229`, one `RETR /copy/demo.parquet 226`, a second `MLST` and
   `SIZE`, and `QUIT 221`, with no `REST`. ProFTPD here requires the data
   connection to reuse the control connection's TLS session (`spike.conf`
   keeps mod_tls's default), so the 226 also shows that reuse. **Pass** when
   both servers open the copy with step 2's digest and ProFTPD's log shows one
   `RETR` and no `REST`. **Record** the digests and those log lines (`PASS` is
   already hidden). Extended — the pinned data certificate, `close_notify`
   before 226, a server without `SIZE` (B-R30) and vsftpd's refusal:
   `spikes/storage-browser-ftp/results/wp12c-capture.json`;
   `wb/driver/ftp/retrieve_tests.rs`.
4. **Labels and leaks (B-R24). Must.** On the step 2 copy:
   - Overview and Properties also show **Source observations**: Server
     modified, Modification precision "Seconds", the length basis and the
     passed checks ("LSTAT: regular file; size and mtime agreed before and
     after", "LSTAT and open-handle FSTAT agreed at open, periodic checks and
     completion; CLOSE OK", "Exact received length; READ at the stated size
     returned EOF"), with "Proves only the bytes received; cannot prove the
     server file was unchanged during copying or that the copy matches its
     current content." and the sentence on same-size rewrites within the
     precision.
   - Every other page (Schema, a Row Group, a Page and its Bytes page) carries
     the **Copy · SFTP** tag and one **Copy Revision** row, and the Revision
     page shows the copy's `sha256:` Revision, not an ETag or a local file
     stamp.
   - Preview's notes read "Rows read from Copy · SFTP; Copy Revision:
     sha256:…; captured copy (observational); modification time precision:
     Seconds.", and its warnings state the limit.
   - After `SELECT COUNT(*) AS rows FROM data`, the Run Tab's evidence names
     the same `sha256:` Revision, and its Plan names the scanned file
     `prisena-captured-copy-sftp.parquet`, a fixed name rather than a path.
   - Last, after step 11 and with Prisena quit, from the repository root:
     `grep -c -F prisena-captured-copies "$T/open-copy-dev.log"`,
     `grep -c -F -f spikes/storage-browser-sftp/work/client/password "$T/open-copy-dev.log"`
     and `grep -c -F -f spikes/storage-browser-ftp/work/secrets/ftp_pass "$T/open-copy-dev.log"`
     each print 0 (counts only; never print a secret).

   **Pass** when every label is present and the same on every page, and all
   three counts are 0. **Record** screenshots and the counts. Extended — no
   WebView type carries a copy path, credential or pin: `tests/open-copy-wire.test.ts`;
   the Document labels:
   `plugins/formats/parquet/native/src/document.rs`
   `captured_copy_source_facts_state_the_two_evidence_layers_without_local_identity`.
5. **No network after the copy (B-R19). Must.** Stop the SFTP server
   (`docker stop prisena-sftp-owner`). On the step 2 copy open Preview (the
   first window and the nested `payment` field), a Row Group, a Page with its
   Page detail and its Bytes page, and run
   `SELECT COUNT(*) AS rows, SUM(trip_distance) AS distance, MIN(trip_id) AS first_trip, MAX(trip_id) AS last_trip FROM data`
   and `SELECT row_group, num_rows FROM row_groups`. In another Window open
   `prisena-demo.parquet` from the Local fixture (Preparation) and repeat.
   Expect every read to work while the server is stopped (the SFTP Root may
   pause with "the server is unavailable"), no unlock sheet, and the same
   rows, Row Groups, Page values, bytes and Query results as the local file.
   Start the server again (`docker start prisena-sftp-owner`): its log still
   holds one `open`/`close` pair for `demo.parquet`. **Pass** when both sides
   agree and nothing failed. **Record** both Query results and the pages
   compared. Extended — every recorded operation against the local-file
   oracle: `crates/prisena-default-worker/src/host_query_tests.rs`
   `captured_copy_recorded_operation_matrix_matches_local_oracle`,
   `captured_copy_deep_field_preview_matches_local_scope_and_rows`.
6. **Vault lock (B-R16). Must.** Unlock the vault first.
   (a) Choose **Lock new credential use** in Connections, then Open Copy on
   `lineitem.parquet`. Expect the native **Unlock credentials** sheet in that
   Window. Cancel it: the Opening says "Vault unlock was canceled. No copy was
   made. Unlock the vault and try Open Copy again.", and the server log gains
   no `open` line. Open Copy again and unlock in the sheet: the copy runs and
   opens. (b) Slow the SFTP server, Open Copy `lineitem-b.parquet` and, while
   it counts, choose **Lock new credential use**: the copy continues and
   opens, and its `close` line shows the full size. Restore the speed. (c)
   With the vault still locked, use both copies (Preview, a Bytes page, SQL):
   no sheet appears and no `open` line is added. **Copy Again** on one shows
   the unlock sheet, because a new copy needs the vault; cancel it. **Pass**
   on (a)–(c). **Record** screenshots of the sheet and of the cancel
   sentence, and the log counts. Extended: `tauri/credential_vault.rs`
   `copy_unlock_user_cancel_has_the_specific_failure_code`,
   `copy_unlock_cancellation_drops_the_prompt_and_returns_presentation_ownership`;
   a lock after the material was issued:
   `wb/application/sftp_source/tests.rs`
   `sftp_open_copy_delivers_the_wp12b_file_to_a_worker_and_copy_again_is_independent`.
7. **Copy Again (B-R26). Must.** Unlock the vault. Note the step 2 copy's
   Copy Revision, then replace the file on the server with another Parquet
   file:

   ```sh
   docker exec -i -u browse prisena-sftp-owner sh -c 'cat > /data/copy/demo.parquet' < "test-data/delta-json-v1/region=east/part-00000.parquet"
   ```

   On the step 2 copy's Tab choose **Copy Again** (the Pane's button with that
   name, or **Copy Again in New Column** in the Tab list). Expect a new
   Opening and a new copy Tab whose Copy Revision differs from the old one
   and equals `docker exec prisena-sftp-owner sha256sum /data/copy/demo.parquet`;
   the old Tab keeps its old Revision, rows and `SELECT COUNT(*) FROM data`.
   Then use **Edit Access** on `owner-session-sftp` (same host and port,
   password method, the password from
   `spikes/storage-browser-sftp/work/client/password`, pasted as Preparation's
   **Secrets** describes) and choose
   Copy Again on the new copy: the Opening fails with "The connection or Root
   changed. Open the file from the current Root in Explorer.", and the log
   gains no `open` line. Browse the Root again, which rebinds it, and Open
   Copy from the Explorer works. **Pass** on all three. **Record** both
   Revisions, the server digest and the refusal sentence. Extended:
   `wb/application/sftp_source/tests.rs`
   `copy_again_after_remount_queues_on_the_current_drivers_browser_pool`;
   `tests/open-copy-native.test.ts` ("Copy Again gets a fresh source and
   Session while the original remains live").
8. **Delete or revoke during a copy (B-R14). Must.** Create
   `owner-session-sftp-copy` (127.0.0.1:2222, `browse`, password), confirm its
   host key, add the Mount `/data/copy`, open it in a new Window and Open Copy
   `demo.parquet` there (copy P). Slow the SFTP server, Open Copy
   `lineitem.parquet` in that Window and, while it counts, delete the
   Connection (Connections › **Connection actions** › **Delete Connection**).
   Expect the Opening to end with "Access to the copy source was revoked. Open
   the file from the current Root in Explorer." and no new Tab; the log shows
   that copy's `close` line with fewer bytes than the file holds, or none.
   Copy P still answers Preview, a Bytes page and SQL. **Copy Again** on P
   fails with the same revoked sentence. Restore the speed. **Pass** on all of
   it. **Record** the sentences and the log lines. Extended — revoking an
   earlier Revision instead (Edit Access, then **Revoke Previous Revisions**
   during the copy) stops it the same way; published copies after an edit,
   deletion or revocation: `wb/application/sftp_source/tests.rs`
   `repair_p1_published_copy_jobs_survive_connection_changes`; FTPS:
   `wb/application/ftps_source/tests.rs`
   `ftps_copy_stops_real_retrieve_and_refuses_late_or_pending_trust_delivery`.
9. **Copy limits (B-R8).** Close every copy Tab first: an open copy of the
   same file is focused instead of copied.
   (a) **Must.** Slow the SFTP server, Open Copy `lineitem.parquet` and, while
   it counts, Open Copy `lineitem-b.parquet` in the same Root. The second
   Opening fails at once with "Too many copies or other operations are in
   progress. Wait for one to finish and try again.", and the log gains no
   `open` line for `lineitem-b.parquet`. Restore the speed; once the first
   copy has opened, Open Copy `lineitem-b.parquet` works. **Record** the
   sentence and the log.
   (b) **Extended, about 10 minutes.** Close every copy Tab. Open Copy
   `lineitem.parquet` and use **Copy Again** until a copy is refused: the
   expected count is `floor(2147483648 / file_bytes)`, using the size printed
   by `ls -ln` (seven for the 268,452,664-byte fixture). Spread them
   over the SFTP and FTPS Roots or wait out the attempt budget, and make the refused one on the SFTP
   Root. It fails with "The temporary-copy storage limit was reached. Close an
   unused copy and try again.", and its `close` line shows `bytes read 0`: the
   quota refused it after the size was observed and before any data. Close
   one copy Tab; a moment later Copy Again succeeds. Keep the copies open for
   step 10.
   (c) Not run natively: the free-space floor (it needs less than 2 GiB plus
   the copy free on the startup volume) and the two-per-process limit;
   covered by `core/captured_copy/storage_tests.rs`
   `the_quota_and_the_free_space_floor_refuse_before_any_byte`,
   `a_full_volume_while_writing_is_capture_disk_space`,
   `slots_bound_process_and_binding_concurrency` and
   `core/captured_copy/runtime_tests.rs`
   `a_quota_or_volume_without_room_refuses_before_the_connection_attempt`.
   **Pass** on (a), and on (b) when run.
10. **Crashes (B-R20). Must.** Quit any other Prisena, and set
    `S="${TMPDIR%/}/prisena-captured-copies"`.
    (a) The Worker, first, while copies are open (step 9b's, or at least one
    `lineitem` copy): note `df -k "$TMPDIR"` and
    `lsof -nP -a -p "$(pgrep -f 'prisena-default-worker --plugin parquet')" +L1`,
    which lists one regular file with NLINK 0 (an unlinked copy) per open copy.
    Then `pkill -9 -f 'prisena-default-worker --plugin parquet'`. Worker
    Availability reports the Parquet Worker failed and the copy Tabs' Sessions
    lost, and `df -k "$TMPDIR"` gains about the copies' total. Choose **Retry
    Worker**, then Open Copy `lineitem-b.parquet`: after step 9b filled the
    quota, this succeeding shows that the end of the Worker's epoch released
    it.
    (b) The Host, during a copy: slow the SFTP server and note
    `df -k "$TMPDIR"`. Open Copy `at-limit.parquet`; once at least 100 MB are
    copied, check that `ls -A "$S"` lists no `copy-` name, that
    `lsof -nP -a -p "$(pgrep -x prisena)" +L1` lists one regular file with
    NLINK 0, and that `df -k "$TMPDIR"` shows less free space. Then
    `pkill -9 -x prisena` (stop the dev command with Ctrl-C if it keeps
    running). Within a few seconds `pgrep -fl prisena-default-worker` lists
    nothing, `df -k "$TMPDIR"` is back near the first reading and `ls -A "$S"`
    still lists no `copy-` name. Restore the speed, start the opt-in mode
    again, and list `$S` once more.
    **Pass** when no named copy appears at any point, the space returns after
    each kill and (with 9b) the quota is free again. **Record** the `df`
    readings, the `ls` and `lsof` line counts (not their paths) and a
    screenshot of Worker Availability. Extended:
    `core/captured_copy/storage_tests.rs`
    `a_crash_while_writing_leaves_no_name`,
    `a_crash_before_the_unlink_leaves_an_empty_name_that_startup_removes`;
    `wb/application/sftp_source/tests.rs`
    `open_copy_without_a_source_release_ack_keeps_quota_until_epoch_end`.
11. **Responsiveness (B-R27). Must.** Open three Windows: the SFTP
    `/data/copy` Root, the ProFTPD `/copy` Root and the Local fixture with
    `big/` expanded. At full server speed, choose Open Copy on
    `at-limit.parquet` in the SFTP Window and at once in the FTPS Window (two
    512 MiB copies together), then switch to the third Window and, while both
    count, scroll `big/`, expand and collapse a folder, switch Tabs, open the
    Connections view and run a Query on an open local file. Expect each action
    to answer without a spinning cursor or a visible pause, and both Opening
    Tabs to keep counting; both copies then fail to open, because their bytes
    are zeros. If both finish before you can act, repeat with both servers
    slowed so that each takes at least 30 s, and record which variant ran.
    **Pass** when the third Window stays responsive throughout. **Record**
    each copy's duration (SFTP: the times of its `open` and `close` lines in
    `/var/log/messages`; ProFTPD: its `RETR` line's time minus its first
    `MLST` line's time), any pause seen, and optionally Activity Monitor's CPU
    for `prisena`. These are the first native M4 numbers in the verification
    record.

Result, for a #912 comment:

```markdown
**SFTP/FTPS Open Copy owner smoke** (LOCAL_ACCEPTANCE)

- Date; commit; macOS and hardware; build selection; App/Worker pair:
- Server slowing (container, `--cpus` value):
- Steps 1–11, Must: pass / fail each:
- Extended run or "covered by": 1 (key under review), 9b, 9c:
- Digests (steps 2, 3, 7):
- M4 (step 11): copy durations, pauses seen:
- Failures; server limitations; not run, and why:
```

Record failures and server limitations separately. The copy bounds (512 MiB
per copy, 2 GiB of live copies, two copies in progress per process and one per
Connection credential Binding, the 2 GiB free-space floor, the 10-minute
wall) are D8 values,
“已按 owner 授权委托采纳（2026-10-31），可由测量修正”. The run-sheet's teardown
removes the servers, their volumes and the session profile; also delete
`"$T/open-copy-dev.log"` and, when no longer needed,
`target/m1-remote-open-measurement`. Native Open Copy acceptance remains
pending until this workflow is actually executed.

## Delta/Iceberg ordinary local read-only verification — f985

The [scoped native record](research/delta-iceberg-local-read-only-native-verification-20261027.md) completes the finite ordinary
local workflow on the Saved f985 App/Worker pair. Delta COUNT/SUM(id) is
601/180300; Iceberg COUNT/SUM(id)/COUNT(region) is 514/65792/384. Preview paging,
actual Plan/Profile, read-only refusal/recovery, controlled hold cancellation,
source mutation/refusal/restored new Open, and held data-role footer
inspection are observed. Retained Runs survive File close; all Runs close to
source FD 0, the same Workers support fresh Open, and normal Quit is followed
by the Host/five Workers disappearing. System/light/dark and the measured
400×270 main window are verified with existing scroll/dock controls.

The two actual closed Rows tests separately exercise the new Saved f985
Worker using an explicitly source-equivalent cc4 harness. Delete-role footer,
active decoder cancellation and numeric account/last-alias evidence remain
separate semantic/confined tests; GUI claims no fabricated cross-process
account counters or child exit-code 0. This run's selected-JSON Raw evidence
is UTF-8, not hex. Unsupported CDF/member detail/wide families retain their
explicit boundaries. Original inputs and final bundle bytes/modes are verified.

The full 122-command feature matrix passes by explicit source composition:
commands0–59 actually pass at 4d6; commands60–121 actually pass at 0bf72c90
after the test-only Delta/no-query repair. The remaining62 exit0 in1136.133s
and all four guards pass; original whole-false/guard-stop records are retained.
The [table plan](TABLE_FORMAT_PLUGIN_PLAN.md#current-integration-status--2026-10-27)
binds the actual result and source bridge; App/native source stays f985. Final
documentation, independent PR review and publication remain open. Earlier dependency/metadata
native records retain their original source and scope.

**Selected HDFS Reader gate — unimplemented and unverified.**
[ADR-0228](decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) and
[HDFS Reader](HDFS_READER.md#qualification-and-activation-gates) require the
actual same-binary single-Job role, endpoint bootstrap, post-confinement Hello
and private credential delivery before application activation. Historical
helper/component results and this checklist qualify none of that path; the
normal one-Format-Worker-per-plugin/four-lane/build-identity route remains.

Required evidence covers admitted IPv4/IPv6 NN/DN access and actual KDC/DNS,
other endpoint and authentication-file denials; the exact controlled MIT/client/
server and app-bundle ABI/loading closure; stale epochs/readiness, concurrent
identities, expiry/revocation/late supply; source/cipher/mutation/final fences;
cancellation/crash/hang, actual exit/reap and orphan refusal. Verify the shared
application HDFS controller across Readers, Host preparation/discovery and
Format Worker HDFS aliases, all transport copies and last-value ownership.
Final publication needs the Host's correlated receipt after actual Reader
reap/copy cleanup; source quiescence and account-zero are separate observations.
The ordinary S3 Format Worker's broad network grant is not a Reader no-KDC proof.

Then exercise real native vault/keytab/Connection/check/list/Open, bounded live
reads/Preview/read-only SQL and retained Session behavior against authentic
oracles. [Reader qualification](https://github.com/prisena/prisena/issues/813),
[Host acquisition](https://github.com/prisena/prisena/issues/814), source/GSS and
[integration handoff](https://github.com/prisena/prisena/issues/760) remain open.
Record exact source/artifact/server bindings, passed and rejected runs and cleanup
outcomes in the implementation ledger. No new test command, root dependency,
native support, production deployment or distribution acceptance is claimed.

The local read-only ORC development selection uses
`PRISENA_BUILD_CONFIG=build-configs/orc-development.json bun run dev`.
Open a disposable copy of `test-data/orc-inspection-v1.orc` and check its four
rows, two Stripes and LONG `id` field. Browse Schema, Stripes, Stripe #0,
Column #0 (a STRUCT with no Streams), Column #1 and its DATA Stream through
the Outline and page links. The empty Column must remain a valid page with
an explicit absence. On Stream Bytes compare `fe 02 04` at file offset 3
with the file, then modify the disposable file in place and confirm a new
Bytes read fails `sourceChanged` while retained metadata remains readable.
Preview returns ids 1–4; a window spanning the Stripe boundary returns 2–3.
Query `SELECT COUNT(*) AS rows, SUM(id) AS ids FROM data` returns 4 and 10.
Check one real Run's Results, Plan and Profile; read-only SQL refusal, a held
Query's cancel and another Query after cancellation. A file mutation must
refuse live Preview/Query as well as Bytes. Generate a separate richer fixture:

```sh
cargo run -p prisena-orc --locked --features test-support --example generate_rich_demo_orc -- /tmp/prisena-rich.orc
```

Its real Preview/`SELECT * FROM data` retains nullable Unicode text, a sparse
Union, List and Struct values. Count/sum/count(label) are 3/6/2; summing
`details.score` yields 400. Check repeated scans/self-join and SQL LIMIT;
the Query guard must observe drained readers before its final Revision fence.
Parquet must retain its existing Preview/Query/Generate controls.
For index detail, generate `generate_index_demo_orc -- /tmp/prisena-index.orc
none` with the same leaf/test-support command. Its one Stripe has ROW_INDEX,
BLOOM_FILTER, BLOOM_FILTER_UTF8 and DATA Streams at ordinals 0–3. Open each
index Stream, follow its entries and raw-vector links, and compare positions
`[0,0]`/`[0,1]`, stored integer min/max/sum 1 then 2, hash count 3 and two set
bits in fixed64 words `81`/`03` or UTF-8 bitmap bytes `81`/`03`. Synthetic Bloom
bits establish no membership promise. DATA retains its raw Bytes route and
no index decoder. Repeat one compressed fixture, source mutation, cancellation
and Session close; the original 114-byte fixture must remain unchanged.
Check light/dark/system and the 400×270 minimum window. This is a
checklist; completed runs and tested commits belong to the
[execution ledger](FORMAT_REINTRODUCTION_PLAN.md).

The Avro selection is `build-configs/avro-development.json`; the combined
`build-configs/format-development.json` includes Parquet, ORC and Avro. Use the
Start page's format-specific Open button. Open a disposable copy of
`test-data/avro-demo-v1.avro`: three rows, two Deflate Blocks and 15 fields.
Check Header metadata/sync, Writer Schema/named references and original JSON,
Data Blocks paging/Outline, Block #0's stored bytes against the file and its
separate decoded bytes against raw Deflate output. Preview and `SELECT *`
must preserve nullable values, dense Union, nested and empty records, arrays/maps,
logical values and binary fields. `SELECT COUNT(*) AS rows, SUM(id) AS ids,
SUM(nested.n) AS nested_sum FROM data` returns 3/6/−6. Check self-join, LIMIT,
read-only refusal, Results/Plan/Profile, held Query cancellation and recovery.
Generate a fresh 1,025-row/205-Block rich fixture to check paging and cross-batch
Union offsets using the leaf example. Mutating only a disposable source must
refuse fresh Preview/Query/Bytes while retained Header/Schema remain readable;
Open Latest must acquire a fresh Session after restoration. Close Sessions,
check light/dark/system and minimum-window presentation, and verify both other
formats still work in the combined build. Record exact tested commits and
actual observations in the execution ledger; this checklist alone proves none.

The intermediate Delta metadata selection is `plugins/paused/delta/build-configs/delta-development.json`.
Use **Delta Lake table** and choose a disposable directory copy of
`test-data/delta-json-v1`. Canceling the native directory picker must leave no
Session. JSON-only Open shows Version 1, one active Add and two captured JSON
commits; Schema includes score, real timestamps remain declared or absent.
Existing retained pages survive source changes; Open Latest acquires a new
Version and refuses missing required input.

For checkpoint acceptance, generate/verify a disposable canonical source:

~~~sh
cargo test -p prisena-default-worker --locked --no-default-features --features plugin-delta,test-support --lib write_disposable_delta_checkpoint_fixture -- --ignored --nocapture
~~~

The helper prints a create-new native root; canonical `test-data/delta-checkpoint-v2`
is checked, never overwritten. The V2 JSON base is Version 8, its actual
Parquet sidecar holds a base Add and tombstone, and JSON 9 supplies a later
Add, signed transaction update, removed domain action and real commitInfo.
Open shows Version 9, two active files, one JSON tail commit and eight
checkpoint records across two checkpoint members. Base Add's original Version
stays unknown; the tail Add is Version 9. History contains only actual commit
9, never a synthesized commit 8. Inspect protocol/schema/metadata, checkpoint
root and sidecar facts, the explicitly unprojected stats field path and
tombstone/transaction/domain pages. The transaction is -2; the domain's removed
flag is retained as latest action evidence. Long metadata/tag values have full
decoded windows and source provenance.

Open each member's standard Bytes page and browse beyond byte 16384. Compare
the real root JSON and sidecar Parquet bytes; the sidecar is intentionally
larger than one grid window. These are captured bytes: removing/replacing
members leaves all retained projections/Bytes readable, while a fresh Open
validates a new complete recipe and refuses required missing, changed or
invalid members. Valid original JSON outside the standard text character set
must remain exact in Bytes, with no rewritten text presented as original.
Repeat real classic, multipart and Parquet V2 roots and an empty tail; the
matrix's actual generated cases are in the Host tests. Unsupported physical
layouts/codecs fail explicitly without selecting an older recipe.

The common table file size/source modification time remain absent; its
publication time stays independent. Delta still offers no Preview/Query or
Generate. Check malformed/duplicate JSON, incomplete parts, bad sidecars,
cancel/retry, stable Revision across unchanged Opens, explicit latest
acquisition, all appearances/minimum-window presentation and Parquet regression.
Close all File/Run Tabs and verify source FDs drain on the same live Workers,
then quit. The [table ledger](TABLE_FORMAT_PLUGIN_PLAN.md) records exact
tested sources/hashes and completed observations; this checklist performs no
acceptance and does not complete the later row/Iceberg stages.

### Delta SQL metadata tables (2026-10-28, not yet accepted)

`files`, `tombstones` and `history` (ADR-0234) came after f985. Rust, Host and
Browser Mock checks cover them, and the spawned confined rows gate queries
them on a branch-built Worker. A native run would, on a source-bound
App/Worker pair and a disposable row-admitted Delta table:
- check that SQL completion offers the three tables and their columns beside
  `data`;
- run `SELECT * FROM files`, `SELECT * FROM tombstones` and
  `SELECT * FROM history ORDER BY version`, and compare them with the Files,
  Tombstones and History pages;
- join `data` with `files`, check that the Run names both tables, and that
  closing the Run leaves the Workers idle;
- touch a data file, see the next statement over `files` fail as
  `sourceChanged`, and recover with a new Open;
- open a Delta table whose rows are refused and see no tables offered.

## Hudi active-metadata native workflow

Use `build-configs/hudi-development.json` with a fresh matched app/Worker pair.
The source adds bounded active metadata to the earlier properties-only Open;
the record at `c64fb874` below qualifies only that older source. Copy exact H1
v6/v8/v9 fixtures into disposable directories and retain their source/archive
bindings. For 6/1 the fixed namespace is `.hoodie`; for 8/2 and 9/2 it is
`.hoodie/timeline` with absent/default `hoodie.timeline.path`. Unsupported
profile/path declarations must remain labelled properties-only, never direct I/O.

Overview must say **Active metadata only**, and Snapshot, logical row counts,
Preview, Query and Generate must remain absent for Hudi. Browse every 16-entry
active catalog window. Compare native listing order, exact names/UTF-8 hex,
kind/observed length, requested/completion/action/state filename declarations and
canonical payload links with captured source. Legacy completion interpretation
stays absent. A requested marker beside a completed filename remains a separate
declaration, without implying an unresolved or admitted snapshot.

Browse raw instant windows (at most 8 KiB each), including zero-byte members
and a member spanning windows, and compare exact original hex/Bytes offsets.
Pending/completed payload semantics are not interpreted. Unknown noncanonical
payloads must remain unread; archived history and data files are outside this
source's capture. Check an absent layout-2 namespace and distinguish wrong-kind,
symlink/special member, malformed name, per-file/aggregate and entry-limit
refusals. Failed or canceled Opens publish no Session, and the same Worker must
recover after source restoration. Old inline evidence stays unchanged after
source mutation/removal; Open Latest captures fresh evidence and Revision.

Perform actual post-confinement process tests, then paired macOS picker cancel,
Open/browse/Bytes, error/recovery and source-change checks. Repeat system/light/
dark and the 400×270 minimum window with keyboard access. Close every File/Run,
prove source FDs retire on the same live Workers, then normal Quit. Recheck
Parquet Preview/COUNT/Plan/Profile/Generate in the same selection. Record exact
commit, artifact/build identities and observations in a new source-bound record;
this workflow itself is not acceptance and does not complete H2–H6.

The [2026-10-27 active-metadata record](research/hudi-active-metadata-native-verification-20261027.md)
binds completed scoped qualification to clean source `4fc02769` and its matched
debug App/Worker: full automated/34-selection checks, actual confined gate,
v6/v8/v9/raw/Bytes, native themes/minimum window, source-change/refusal/recovery,
Parquet regression, same-live-process source-FD retirement and normal Quit/reap
with scratch removal. The later documentation-only merge preserves every
compiled input. No frozen COW recipe, Hudi Preview/SQL or MOR acceptance follows.

### Held Hudi footer pages (2026-10-28, not yet accepted)

`hudi.physical` came after the c0/f7 qualification. Its
[footer ledger](../plugins/formats/hudi/native/FOOTER_INSPECTION.md) records
the Rust, Host and confined checks. A native run would, on a source-bound
App/Worker pair and disposable COW and MOR tables:
- open the COW recipe's Footer link and a file slice's "Parquet footer" action,
  and a MOR association window's Base row link;
- walk the physical schema, Row Groups, one Row Group and one Column Chunk,
  each back to its file, metadata only;
- grow the base file or rewrite a Required commit, see `sourceChanged`, and
  recover with a new Open;
- check System/Light/Dark and the 400×270 window.

### Hudi SQL metadata tables (2026-10-28, not yet accepted)

`timeline`, `properties` and `files` (ADR-0234) and Hudi's Query column hints
came after the c0/f7 qualification. Rust, Host and Browser Mock checks cover
them, and the spawned footer gate queries them on a branch-built Worker. A
native run would, on a source-bound App/Worker pair and disposable COW and
MOR tables:
- check that SQL completion offers the three tables, and `data`'s columns
  with the `_hoodie_` columns first;
- compare `timeline`, `properties` and `files` with the timeline, properties
  and recipe (or MOR association) pages;
- join `data` with `files`, and check that closing the Run leaves the Workers
  idle;
- grow a held base file, see a statement over `properties` alone fail as
  `sourceChanged`, and recover with a new Open;
- open a metadata-only table and see no tables or column hints offered.

### Hudi file-slice Preview (2026-10-28, not yet accepted)

A COW file slice page's own rows (S6d2) came after the c0/f7 qualification.
Rust, Host, spawned confined and Browser Mock checks cover them. A native run
would, on a source-bound App/Worker pair and a disposable COW table:
- open a file slice page and run its "Preview data": its base file's rows,
  with the slice as their scope and a Base file column on every row;
- open that column's link and land on the footer page the slice page's
  "Parquet footer" action opens;
- grow the base file, see the slice's Preview fail as `sourceChanged`, and
  recover with a new Open;
- check System/Light/Dark and the 400×270 window.

## Historical Hudi properties-only native workflow

The intermediate selection is `build-configs/hudi-development.json`. Run the
paired native app with `PRISENA_BUILD_CONFIG=build-configs/hudi-development.json
bun run dev`, and open a disposable directory copy of
`test-data/hudi-properties-only` using **Hudi table**. Canceling its native
directory picker must leave no Session. This fixture contains properties only,
not a valid Hudi snapshot. The [Hudi plan](HUDI_PLUGIN_PLAN.md) owns actual
source-bound checks; this checklist performs no acceptance.

Open must visibly say properties-only, with no checksum/table-validity,
timeline, schema, snapshot, active-file or logical-row evidence. Common table
file size/source modification time stay absent. Overview shows the captured
member and its actual source/decoded/occurrence counts. Properties preserves all
12 ordered occurrences, including `first` then `last` for the duplicate key,
`onetwo` for continuation and `数据` for the Unicode escapes. Schema JSON is a
property declaration, not an admitted Schema. Raw hex and the full captured
Bytes window must match the literal member, including its escaped source.

All properties/raw/Bytes pages arrive inline. Removing or changing the source
after Open must not change their retained evidence or cause a later source
read. Open Latest makes a fresh Session/Revision, and refuses a missing,
symlinked, FIFO, directory or malformed selected member without fallback.
Property values that look like paths remain declarations. Query/Preview and
Generate are absent for Hudi; ordinary Parquet Query/Generate remain available
in this selection. Check error recovery, File/Window release and actual Worker
source-FD retirement. Check system/light/dark, keyboard navigation and 400×270.
These checks qualify only this Open slice; COW/MOR rows and the full Hudi goal
remain separate stages.

The [2026-10-26 scoped native record](research/hudi-properties-native-verification-20261026.md)
binds properties-only acceptance to source `c64fb874` and its exact debug
app/Worker pair: actual confined Open/refusal/recovery, three appearances,
native 400×270 scrolling, same-Worker source-FD retirement, Parquet Preview/
Query/Generate regression and normal Quit. Full workspace and 30-selection
Worker checks pass separately at that same source. No timeline or Hudi row
authority follows from this scoped acceptance.

## Iceberg selected-JSON native workflow

Use `PRISENA_BUILD_CONFIG=build-configs/iceberg-development.json bun run dev`.
Choose the table root, then the exact metadata JSON member. Check picker cancel,
wide Snapshot IDs, Properties/raw pagination and explicit hex for literal control
bytes. Mutate only a disposable selected member: retained pages remain readable,
fresh Open refuses invalid metadata, and restoration permits a new acquisition.
Check System/light/dark and the native400×270 minimum window, then affected
Parquet Preview/COUNT/Plan/Profile. Close every File/Run, verify source FDs reach
zero on the same live Workers, and quit normally. No manifest/data/delete or
Iceberg row authority follows from this intermediate JSON workflow.

The [2026-10-24 scoped record](research/iceberg-json-native-verification-20261024.md)
binds functional/confined/three-theme/cleanup results to paired305cd0f5 and
historical automated gates to984db983/main6fa21acf. A separate third cohort at
the same305cd0f5 pair completes native400×270 presentation and normal Quit.
This checklist and earlier Browser Mock views do not themselves perform that
acceptance. The later main638-aligned source37454827 now has its own fresh
206.375s paired build, confined Parquet7/Iceberg2 and explicit-member/raw/
Parquet COUNT/Plan/Profile/retained-Run/normal-Quit native smoke. These scoped
new observations do not relabel the earlier305 full/minimum evidence. Final
standard-suite results and independent review remain separately recorded.

## Paimon local metadata native workflow

Use `PRISENA_BUILD_CONFIG=build-configs/paimon-development.json bun run dev`.
Paimon is an explicit local development selection with metadata and the finite
append Query profile below. For metadata, use a disposable
copy of `test-data/paimon-standard-v1`; picker cancellation must publish no
Session. Ordinary append Open should select Snapshot2/Schema0, two active
identities and seven captured members. Inspect exact wide declarations, complete
schema/options, list/file/index declarations and original Raw bytes. Decoded
facts and original byte windows retain their distinct provenance. Data and DV
payloads are not read and logical row totals are not fabricated.

Exercise empty/schema-only and selected-schema link refusal, stale LATEST plus
an unrelated new Schema, retained pages after selected-source corruption, fresh
Open Latest refusal without fallback and restoration/Retry. An actual minimum
window is 400×270; check System/Light/Dark Raw and scrolling, using exact app/PID
identity when automating geometry. Retained runs and source FD release must be
observed on the same live Workers, then normal Quit. In the paired Parquet
profile check Preview paging, COUNT 6000, Results/Plan/Profile, native DELETE
refusal, held cancel and successful recovery. These are checks to execute,
not results conferred by this checklist.

The [2026-10-26 record](research/paimon-metadata-native-acceptance-20261026.md)
closes the finite P3 metadata workflow using the complete Eb GUI run, final
`aa5f78ce` formal/source-artifact checks and new aa5 paired processes. It keeps
the full executable hashes, actual 400×270 geometry, failures/retries, ignored
test counts, finite original metadata payment and source cleanup distinct.
This is no Paimon Preview/Query, PK/delete/DV row, whole Query P/W or release
acceptance; P4/P5/P6 remain required.


### Finite append Query workflow

Use disposable copies of `test-data/paimon-append-read-v1/{append,partitioned,empty}`.
The append Snapshot2 has 11 rows across two files; compare all flat values,
NULL/empty strings, duplicate rows, exact integer extrema and Unicode. Check
COUNT=11, id=7 count=3, self-join id=7 count=9, filter then LIMIT, four actual Plan
phases and genuine Profile observations. Group the partitioned table by `p/name`:
NULL=3 and literal `x/y%:`=3. Schema-only empty data retains four typed columns,
zero rows and COUNT=0. DELETE must fail. Cancel a genuinely Running cross-join
COUNT and recover in the same Worker/Session.

Mutate only a disposable held data source: fresh COUNT must refuse
`sourceChanged`, with prior results still readable. Restore original bytes and
use Open Latest for a fresh Session. Close File Tabs with Runs retained, then
close Runs and verify actual source FDs reach zero. Check native results at
400×270 in System/Light/Dark, restore appearance/geometry and exercise normal
Quit during actual execution; recorded Host/Worker identities and scratch paths
must disappear. The paired Parquet COUNT remains 6,000.

The [2026-10-27 record](research/paimon-append-query-native-acceptance-20261027.md)
passes this bounded workflow at exact `ed2a1203`, with actual confined Worker,
source/artifact/C binding and affected automated checks. Preview, PK/MOR/DV and
admitted schema evolution remain unfinished; this does not close P4–P6 or
qualify release distribution or unlisted row profiles.

### Ordinary finite PK/Preview native acceptance at4719

The [current record](research/paimon-production-pk-query-verification-20261027.md#ordinary-preview-and-current-main-verification--2026-10-27)
separates the14-gate `78af00ae`/`ade0edb7` Rust composition, current wire checks,
fresh ordinary no-test-support Worker and2 Paimon/7 shared confined checks.
Ordinary Open, Metadata Preview, Data Preview and Query are declared through
five Functions. Preview selects the finite512 MiB/K1, thread1/partition1/batch256
operational profile. The later [paired native record](research/paimon-finite-local-read-only-native-acceptance-20261027.md)
accepts the listed finite local scope on the exact4719 App/Worker pair.

Use a fresh source-bound App/Worker pair and disposable admitted append/MOR/DV
tables. Compare literal Preview/Query values and typed-empty schemas, offset
windows, full-EOF totals, actual Plan/Profile and SQL write refusal. An
all-partition schema retains metadata without offering Rows; unsupported widths,
types or names keep explicit limitations. Exercise real cancel/recovery,
Required data/DV mutation/refusal and a new Open after restoration, retained
Runs, same-Worker FD retirement and normal Quit. Repeat Parquet regression,
System/Light/Dark and actual400×270 presentation. Record tested source/artifacts
and only the observations actually completed; this checklist grants none.

At4719 the listed finite P4/P5/P6 workflow is complete: Preview pagination,
typed-empty and admitted PK/DV/sequence/evolution cases, source refusal/recovery,
retained Results/Plan/Profile, same-worker FD0 and normal Quit during a genuine
development-held Query. The actual backend/payment binding qualifies the named
local profile, not RSS. GUI cancellation uses explicit held test controls;
CPU-decoder/Preview cancellation and blocked-I/O latency are not claimed.
RuntimeOS27.0.1 and deploy26 remain distinct. Earlier metadata, append and private
records retain their original sources; the record states the finite limits.

### Held Paimon footer pages (2026-10-28, not yet accepted)

`paimon.physical`, a sixth Function, is outside the 4719 acceptance. Its
[footer ledger](../plugins/formats/paimon/native/FOOTER_INSPECTION.md) records
the Rust, Host and spawned confined checks. A native run would, on a
source-bound App/Worker pair and disposable append, MOR and DV tables:
- open a file under Data files and its "Parquet footer" action;
- walk the physical schema, Row Groups, one Row Group and one Column Chunk,
  each back to its file, and compare Rows with the declared physical records;
- grow the file or rewrite a Required member, see `sourceChanged`, and recover
  with a new Open;
- check System/Light/Dark and the 400×270 window.

### Paimon SQL metadata tables (2026-10-28, not yet accepted)

`snapshots`, `schemas`, `manifests` and `files` (ADR-0234) are outside the
4719 acceptance. Rust, Host and Browser Mock checks cover them, and the
spawned confined Query gate reads them on a branch-built Worker. A native run
would, on a source-bound App/Worker pair and disposable append, MOR and DV
tables:
- check that SQL completion offers the four tables and their columns;
- compare `SELECT * FROM files` and `SELECT * FROM manifests` with the Data
  files and Manifests pages, and `snapshots` with the Snapshot page;
- join `data` with `snapshots`, and check that closing the Run leaves the
  Workers idle;
- change a data file, see a statement over `files` alone fail as
  `sourceChanged`, and recover with a new Open;
- open a table whose rows are refused and see no tables offered.

### Paimon data-file Preview (2026-10-29, not yet accepted)

An append data file's own rows, and every append row's file (S6e), are
outside the 4719 acceptance. Rust, Host, spawned confined and Browser Mock
checks cover them. A native run would, on a source-bound App/Worker pair and
disposable append and MOR tables:
- run the landing page's "Preview data" and see a Data file column whose
  links open each file's page;
- run a Data file page's "Preview data": that file's rows, with the file as
  their scope;
- change a data file, see the file's Preview fail as `sourceChanged`, and
  recover with a new Open;
- on a MOR table, see no Data file column and no rows on a file's page;
- check System/Light/Dark and the 400×270 window.

### Table Open caveats and titles (2026-10-29, not yet accepted)

The table plugins' caveats and titles (alignment S7a) came after each
format's native qualification. Rust, Host and Browser Mock checks cover them.
A native run would, on source-bound App/Worker pairs for Delta, Paimon and
Hudi:
- open each table and see its directory's name as the Tab title and the
  breadcrumb root;
- see the Properties Tool's "Open Attempt caveats", which name the Version,
  Snapshot or instant the Session stays at;
- open a table whose rows are refused and see why, first among the caveats
  and in the Rows card's "Preview and Query";
- open a Paimon Snapshot page and see its logical rows as not counted, read
  by Preview;
- check System/Light/Dark and the 400×270 window.

### Table footer ways in and back (2026-10-29, not yet accepted)

Alignment S7b's links came after each format's native qualification. Rust,
Host, spawned confined and Browser Mock checks cover them. A native run
would, on source-bound App/Worker pairs:
- Delta: open a held file's footer from the Files listing's Footer column
  and from its File page's first action, and return through "Declared Add";
- Paimon: open a held file's footer from the Data files listing, run its
  "Preview data", and return through "Manifest entry";
- Hudi: from the Slices catalog run a slice's rows and open its footer,
  return through "File slice", and open a file group from a landing bar;
- check System/Light/Dark and the 400×270 window.

### Table names, column hints, evidence and deeper pages (2026-10-29, not yet accepted)

Alignment S7c–S7g came after each format's native qualification. Rust, Host,
spawned confined and Browser Mock checks cover them; the Hudi COW and MOR
gates need the hudi-rs archive and were not run. A native run would, on
source-bound App/Worker pairs for Delta, Paimon and Hudi:
- open a held file's footer and see Parquet's page kinds ("Row groups",
  "Column chunk") and its codec and encoding marks;
- see Delta's and Paimon's pages titled by their subjects (a file by its
  name, a Paimon schema by its ID) in listings, Outline rows and crumbs, and
  Hudi's crumbs trail the Outline rows above each page;
- see each landing's Rows block name the columns its Preview reads, and the
  first Query draft list those top-level columns;
- see Paimon's declared table, and Hudi's declared record key, partition and
  precombine fields, in the landing's Properties Tool;
- on Hudi, read a JSON instant window as JSON Code, see its Bytes view mark
  the tokens the evidence pages read, and page windows from the subject bar;
- open each deeper page and see figures first, then at most one picture,
  then its details;
- on Delta, see the Schema page start at the top-level fields, with no root
  row, and a File page list its Add's declared column statistics when it
  declares any;
- check System/Light/Dark and the 400×270 window.

## Opaque-token path encoding regression (2026-10-25)

Source d3582574 on #729 parent 4e9245ab has a fresh ordinary debug Host/release
Worker pair. Use disposable Delta/Iceberg table roots and a Generate parent
whose names contain spaces, Unicode and literal `%2F#?`; select Iceberg's exact
00003 metadata member. Its scoped native regression covers original bounded
Bytes/Raw, selected-member refusal and recovery, existing row-format queries,
ORC in-place mutation/restoration/Open Latest, and a held Query cancel/recovery.
Generate must publish nation (25/300), actually cancel a Generating task, leave
no canceled child/hidden staging, then recover with another nation query.

The completed run records Delta V9/base8, exact Iceberg Snapshot9007199254740993,
nation Profile256 on six operators and lineitem Generating573,440 before cancel.
Seven Files close while original Run1/2/8 retain their Results/Plan/Profile;
closing the remaining tabs gives source FD0 on the same five Workers. Host's
one selected Generate-parent DIR is retained until normal Quit, separately from
source REG0. All six original PIDs then disappear. The tenth complete pair is
preserved; [the table ledger](TABLE_FORMAT_PLUGIN_PLAN.md#p4-prerequisite--opaque-native-sandbox-token-encoding)
keeps source/gate scope and the first disk-stopped build distinct from the
successful retry. This does not repeat appearance/minimum-window acceptance or
qualify production None profiles, constructor C, Delta/Iceberg rows or whole P/W.

## Automated gate

From the repository root:

```sh
cargo fmt --all -- --check
cargo test --workspace --locked --features prisena-default-worker/test-support
cargo clippy --workspace --all-targets --locked --features prisena-default-worker/test-support -- -D warnings
bun test tests
bun run build
bun run format-plugins:check
bun run wire:check
bun run frontend-selection:check
bun run format-host:check
bun run default-worker:check
```

`build` includes TypeScript and plugin import checks. The Host gate checks
dependency graphs only; the Worker gate adds feature-selection tests and
Clippy. Neither reruns workspace format or baseline contract/runtime checks.

The Rust workspace tests are unit tests: integration-test targets, the
prepared-package conformance lane and the Silo lane were removed on
2026-09-26, so no check runs remotely and there is no CI workflow. Vault
changes additionally need the credential crate and Tauri host unit tests
described in [vault acceptance](CREDENTIAL_VAULT.md#acceptance-evidence).
Remote changes have no automated real S3-compatible lane; record such
behavior as not run unless a native check exercises it.

Changes to the Host, the Worker runtime or the Host↔Worker protocol also run
the ignored `spawned_worker` unit tests, which start the built Worker binary
through the Host's supervision (Open, reads, Query, Shutdown and reaping, and
Worker loss with Retry; see [the plugin checks](PLUGINS.md#checks)). They are
not a WKWebView pass and do not replace the native smoke below.

```sh
bun run worker:build
cargo test --locked -p prisena-default-worker --lib --features test-support \
  spawned_worker -- --ignored
```

The table-source prerequisite of ADR-0189 additionally has an ignored native
runtime mechanism proof:

```sh
cargo test -p prisena-format-worker-runtime --locked confined_source_tree_mechanism -- --ignored --nocapture
```

Run it on macOS outside an enclosing sandbox that denies `sandbox_init`.
It re-executes a confined child, uses the production descriptor inbox/source
decode/listing/member helpers, and issues fixture tokens directly in its
test-only parent. It checks read-only subtree access, raw write/outside denial,
limits, release and existing-FD behavior. This is separate from full Host
admission and from Delta/Iceberg GUI or semantic acceptance; those need real
plugins in their later stages. Record completed runs in the
[table-format ledger](TABLE_FORMAT_PLUGIN_PLAN.md), with their tested commits.

## Native smoke

This is the current retest checklist for bridge/backend changes, not a
completed run. Use the real native app, not the Browser Mock.

`bun run dev` shows the development performance line in the Status Bar and
runs its animation-frame loop while the line is visible
([Building Prisena](BUILD.md#development-performance-line)). An acceptance or
baseline record states whether it was on (the default, or hidden with ⌥⌘P
part way) or off (`PRISENA_DEV_STATUS=0 bun run dev`, or a `vite build`
app such as an isolated `tauri build --debug`); measurements meant for
comparison use the off state.

1. Start the app with `bun run dev`.
2. Confirm the Host's `prisena format worker:` log line names the Worker
   binary, its build, and the admitted plugin(s) — for the default build,
   `parquet`. A missing/failing binary or a build mismatch is reported by the
   same line with an actionable remedy (see [Building Prisena](BUILD.md) and
   [description and admission](PLUGINS.md#description-and-admission)).
3. Choose **Open File…** and open `test-data/prisena-demo.parquet` (or another
   Parquet file). Confirm source identity, Revision, schema/counts and
   producer; browse Overview, Schema, Row Groups, Column Chunks and Pages
   through Outline and Breadcrumb; confirm the Preview Tool reads each
   page's rows as the page shows, with no Read to press (ADR-0179), and page
   through them; open a Page to see its Page detail read as it opens
   (ADR-0160). Open the Page's Bytes page
   (ADR-0178) from its preview's chevron on a Page several 16 KiB windows
   long (any Parquet file with Pages of about 1 MiB): go to the stored
   payload's last byte and to a file offset, compare a few bytes with
   `xxd -s <file offset> -l 16 <file>`, switch Hex and Binary and Page and
   File offsets, and on a compressed Page switch to Decompressed. The page
   fills the pane with no card and no frame, laid out as every page is: the
   Page's own identity bar with the bytes mark in the Page's colour, its
   words on one text edge, one section rule, the grid's head band in the
   Page's colour over flat bytes, and the view's chips at the grid's foot;
   every part in its legend, and in the Page's
   preview and picture of its bytes, leads with its own mark, the codec,
   encoding and type after it as tags; the grid itself scrolls while the
   page does not; and the Selected bytes Tool opens in the
   Panel. Click a stored byte and ⌘-click the third after it, see the four
   washed and outlined in accent as one region, apart from every part's
   tint, and compare the Tool's uint32 with those four bytes read little-endian
   (`xxd -e -g 4`); Shift-click to extend the span to eight bytes and see
   int64, uint64 and float64 replace the 4-byte readings, Shift-Left to seven
   and see no number, and Escape to keep one byte. Press a byte and drag
   across three more: the four are selected and read as an int32, in the hex
   and in the ASCII alike; click a byte with the trackpad's usual tremor and
   see that byte alone selected; hold a drag below the grid and see it
   scroll, faster the farther below, and stop on release; then move the
   pointer over bytes with no button held and see nothing selected. Select a header field from the Tool's Header fields list and see its
   bytes selected whole, its value matching the Properties Tool; from a level
   or value byte show the decoded entries. Back returns to the Page, where
   the Selected bytes Tool is no longer offered, and Forward to the same
   selection. Then append a byte to the
   file and confirm the next unread window fails `sourceChanged` while the
   Page's other evidence stays. On every page and Tool
   (ADR-0175): tables rule their columns, head and body, and keep every row
   one line; a value too long for its column ends in an ellipsis whose
   tooltip shows it whole; the Properties Tool's Path keeps the file's name
   while its directories give way, and its subject line repeats neither the
   path nor the Revision.
4. Open **Query** and run `SELECT COUNT(*) FROM data;` against the open file.
   Confirm the Run's own Run Tab opens as soon as the Worker accepts it,
   queued or running with its Cancel, takes focus (unless you moved
   elsewhere after pressing Run), and fills in with its page's Results, Plan
   and Profile views when it succeeds, while the File Tab stays on Query;
   that a failing statement gets its own failed Run Tab and number and leaves
   earlier Run Tabs intact; that while a Run waits or runs Run becomes Cancel
   on the editor page; that the run line names the Current Run with Go to Run
   N and "SQL changed since Run N" once the draft differs beyond whitespace;
   that the Runs menu lists the Session's Runs with Use this SQL (an
   undoable edit that runs nothing) and Edit SQL on a Run page reaches the
   editor, reopening a closed File Tab beside it; that closing a running
   Run's Tab asks first and then cancels and closes it, while closing an
   Editor Window by hand sends such a Tab back to the main window; and that
   with "Collect metrics" unticked the Run keeps its Results and four plan
   phases, the Executed one without runtime metrics. The editor's **Query table
   bindings** help retains Parquet's metadata tables (`row_groups`,
   `column_chunks`, `pages`) beside the `data` binding: run
   `SELECT row_group, num_rows FROM row_groups;`, confirm completion offers
   their columns after `FROM row_groups`, and that the Run's Properties
   name `row_groups` among its Table Bindings. For deterministic cancellation and failure, start with
   `PRISENA_BUILD_CONFIG=build-configs/parquet-development.json bun run dev`:
   a statement beginning with `/* prisena-test:hold */` holds until canceled
   and one beginning with `/* prisena-test:fail */` fails
   ([Building Prisena](BUILD.md#selection)); these controls bypass the
   engine. With Collect metrics on, cancel a long real Query instead (for
   example a three-way self cross join of `data` with an aggregate): it must
   end Canceled within about 2 s, since the terminal barrier stops its
   producers before the Worker returns, and the Session's next Run must start
   normally. A Run that succeeds keeps its Results however late a cancel
   arrives; a cancel that reaches it after its Results are in keeps no
   metrics (Profile: not kept, canceled while keeping), unless the Run had
   already kept them, when the cancel is refused as too late. Run
   `SELECT repeat(chr(1), 1100000) AS v FROM data WHERE trip_id < 0`: the
   optimizer folds a literal that every later plan phase draws, so the Run
   succeeds with no rows, its Plan keeps three phases and names the Executed
   Physical Plan not kept (it would pass the 16 MiB the plan phases are held
   to), and Profile states the metrics budget for one Run. With the Tool Panel closed,
   check the Query editor at 400×270: three visible SQL lines and one Current
   Run line, no page or Window scrolling. Check 980×680 with both Side Bars
   open, an Editor Window and short/narrow splits. The page's own width
   hides the binding text and draws Run and Cancel as their marks below
   576px (Cancel's is the stop square, never Close), then hides the heading
   and uses the Metrics label below 320px. The Current Run line never cuts
   its state: run statements until the Runs menu passes Run 12, then, with
   both Side Bars open, narrow the Window until the Editor group stops
   shrinking (about a 218px page). The line drops the duration, then the
   name beside Go to Run N, then words for icons, keeps Succeeded or Failed
   whole, and names the Run again once its Tab is closed. Scrolling a still
   shorter Pane keeps the header with Run and Cancel in view, also after
   leaving the page and returning; popovers opened at 400×270 stay inside
   the Window. Run/Cancel and the checkbox
   remain available. Only a shorter Pane scrolls the page, remembering its
   position. Check light/dark/system, completion and Undo, full binding and
   refusal help, and a lost Session's Reopen above its retained editor.
   Then organize Run Tabs ([#657](https://github.com/prisena/prisena/issues/657),
   #656 scenario 34). With another file's Tab in the same Pane, each new Run
   Tab opens after its file's last Run Tab, or right after the File Tab when
   that Pane has none, so the file's Runs read in number order; after a lost
   Session's Reopen, the new Session's first Run follows the earlier Runs
   rather than landing before them. Inactive Run Tabs read Run N with the
   whole SQL in hover, and the number is never cut: in the development build,
   fail a Run past Run 10 and confirm that "Run 12" beside the failure badge
   reads in full (and a three-digit one once the many-Tab check below passes
   Run 100). Pin a Run: its pin replaces Close and stays in view, follows a
   move to another Pane and to an Editor Window, and Close from its menu still
   closes it; while its Session closes, the pin is dimmed. A Run Tab's menu
   runs its close, Run, Pin, Use this SQL / Copy SQL, copy, split and window
   groups in that order. Close Other Run Tabs, Close Run Tabs to the Right and
   Close Failed and Canceled Run Tabs count only this file's Runs in that
   Pane, and a zero count is disabled. Every batch, the Pane-wide ones
   included, leaves queued, running and pinned Runs and names them as "Kept
   open: …" in its hover and, under VoiceOver, as the item's description, a
   disabled item's too. The Runs menu's Close Failed and Canceled Run Tabs
   and Close All Run Tabs act across Panes and Editor Windows, name the same
   kept Runs, stay at the menu's foot while its list scrolls, and come after
   the list in Tab order. A closed Run's record stays in the Runs menu with
   Use this SQL, and nothing closes by itself.
   Then open many Run Tabs (#656 scenario 35): repeat a quick statement until
   more than 100 Run Tabs are open. The WebView's memory (Activity Monitor or
   Safari's Web Inspector) grows with the open Tabs without a crash, the
   strip scrolls horizontally, a vertical wheel included, and the Runs menu's
   Go to reaches the first, a middle and the last Run; Close All Run Tabs then
   empties the strip of them and leaves their records.

   Read a succeeded Run from its page. Its Results, Plan and Profile controls
   each state their count. Results reveals its Tool in the bottom Panel by
   default, while Plan or Profile stays in the editor. Hide the Panel: Results
   loses its active state; press Results again and confirm that the Panel
   opens and Results becomes active, including when its Rows or Batches
   address was already selected. Plan or Profile keeps its own selected
   state while Results is shown. Results toggles Rows and Batches: Batches
   states the batch total, and a Run that retained no batch summaries says
   why it has none. Plan shows one retained phase at a time, as Map or Raw;
   selecting an operator reveals its Plan operator Tool in the right Side
   Bar by default (kind, label, attributes with output schema, then its
   summary metrics) with **Show in Profile** and **Show in Raw**, the latter
   marking its Raw line, and a Plan Phase Pair keeps its inline quick look
   on each side. Profile reads every
   Operator Instance's observations, and a Run made with metrics off says so
   and offers its SQL with metrics. Choosing a view by its Tab, a toggle or an Outline
   row adds a Back/Forward position, Back returns to the address before, and the
   next Run opens on the view chosen last. The Secondary Side Bar's Properties
   states the file with its Revision and access (remote requests and bytes
   and the cleartext warning for a remote source), the Results bounds and
   truncated cells, Table Bindings, resource reservation and engine
   settings, the same on every view and whatever operator is selected; a
   queued or running Run's states only what is known so far. Switch between
   two delivered Runs, then a File Tab: Results and Plan operator show only
   the active Run's retained evidence and become inapplicable on the File
   Tab, with no read or refetch. Raw and Phase Pair make Plan operator
   inapplicable. Return to a
   Results address through the Outline, Back/Forward and ⌘1 and confirm that
   each reveals Results, with Plan or Profile still central. The Outline
   lists only the Run's
   addresses, marks the current one, shows a row's view when activated and
   lists nothing under a queued or running Run. Check the Run page with the
   Tool Panel closed on Plan or Profile at 400×270 — below 240px tall the head
   and SQL give way,
   Edit SQL sits beside the Tabs, which show no counts, and each view keeps
   one compact toolbar row; with the editor's SQL changed Use this SQL
   leaves that row and the Tabs keep their marks — at 980×680 with both Side
   Bars open, where the head stays one line ("Run N ●" beside Use this SQL
   and Edit SQL, the state and duration in the status's hover), and in a
   split narrowed until the Editor group stops shrinking (about a 218px
   page), with a queued or running Run (Cancel as its stop mark, "Run 1,234"
   kept once Use this SQL gave way), a failed one and a canceled one: nothing
   wraps and no word is cut. A toolbar strip that scrolls fades at the edge with more beyond
   it. Scroll a failed Run's 400×270 page to its end: Tab and Shift+Tab never
   leave focus under the stuck Tabs and Edit SQL. In a Pane about 440px wide,
   let a running Run with the SQL changed pass 100 s: its head still fits.
   At a 1280px Window with one Side Bar, Plan's phases take their own row and
   its producer reads whole. Check it in an Editor Window, and in light, dark
   and system appearance.

   Then read Runs' Run Evidence (ADR-0181; #656 scenarios 8, 18, 26, 28, 32
   and 33; not yet accepted natively). With Collect metrics on, run the
   Browser Mock's recorded statement (`test-data/mock/documents/parquet/index.json`,
   `query.sql`) against `prisena-demo.parquet` (scenario 18): Profile's
   Operators lists every Operator Instance, including the RepartitionExec that
   reports more than the 64 observations the retired header kept per node,
   whose "All" lists every one; the DataSourceExec keeps its repeated
   `output_rows` of partition 0 as two rows, `1 of 2` and `2 of 2`; a Time the
   engine did not record reads "not recorded" with its exact 0 in the hover;
   and Observations reaches every observation by search. Then the Capture
   Outcomes (scenario 26), none of which changes the Run's state: a succeeded
   Run is complete (no head word; Profile's Tab its count); with metrics off
   Profile's Tab reads `off`; a long real Query canceled with metrics on ends
   Canceled with "partial metrics" in its head, its Plan and Profile offered,
   its Results saying it has no rows and Profile saying why once; with
   "Metrics budget for one Run" lowered to 16 MiB, a statement whose metrics
   exceed it keeps its Results and Plan, and Profile says at least how many
   observations exceeded which budget and to raise it in Settings › Worker;
   a Run canceled while its evidence is delivered reads "metrics not kept"
   and Profile "you canceled while they were being kept". In Settings ›
   Worker, Staged evidence refuses 79 MiB beside the default 64 MiB budget
   and takes 80 MiB (ADR-0183); with Prisena quit, an
   `application-settings.json` whose `workerJobs` is
   `{"stagedEvidenceMib": 64}` opens normally, its budget's row says Runs use
   48 MiB, and both stored values stay until one is changed. Worker loss
   (scenarios 8 and 28): stop the Worker (`pkill -9 -f prisena-default-worker`)
   while a `/* prisena-test:hold */` Run waits — it fails as `workerLost`, and
   every ended Run keeps its Results, Plan and Profile; stopped while a large
   segment is still arriving, the Run keeps its Results, Plan names the phases
   that arrived (`3 of 4`) and Profile says its Worker stopped while they were
   being delivered. Closing a Run Tab during delivery (scenario 32) releases
   its Job and installs nothing: the Tab closes at once, except a Session's
   last Tab, which first waits for the claim to settle and the Session to
   close (meanwhile its page reads Succeeded with no views); the resource report's
   `staged-evidence-bytes` returns to its earlier value once a Run's evidence
   is acknowledged, discarded or released. Across windows (scenario 33): with
   the Worker stopped, move a Run Tab to an Editor Window and back — its Plan
   and Profile still read, since nothing is fetched again.

   Then read the Profile ([#655](https://github.com/prisena/prisena/issues/655);
   #656 scenarios 11–14; not yet accepted natively) on that Run. Operators
   opens on the operator with the highest Σ `elapsed_compute`, its share bar
   and time on the tree;
   By share of time reorders the tree, and a search such as `send` marks the
   RepartitionExecs and dims the rest without changing the tree (scenario 11).
   The inspector reads one line per metric: the engine summary with its rule
   (Σ, min, max, Σ each, or a ratio's Σ/Σ, Σ/set or set/Σ —
   `scan_efficiency_ratio` reads Σ/set), "recorded M of N" beside a time some
   partitions did not record, and a strip with one cell per partition, the
   highest marked; a cell's hover and "highest" name its partition and
   labels, choosing either reads that observation, and choosing a summary
   reads every observation it merged. All N observations lists every one of
   the operator's observations, sortable by value; choosing `send_time` on
   the hash RepartitionExec opens it under a removable chip with heat cells,
   partition × `outputPartition`, and no reading over them; the arrow keys
   keep the active cell in view, and the chip's summary reads it in full.
   Switch to another view and back, to another Tab and back, and move the Run
   Tab to an Editor Window: the toggle stays as it was left; close the Run Tab
   and open the next Run's Profile: it starts folded. Observations (scenario 12) opens
   one row per metric with "listed n / N" once a search or facet narrows it;
   All observations lists every observation in one scrolling table whose foot
   reads "Observations a–b of N"; the search, the operator, metric, partition
   and label facets with their counts, the Not recorded, Repeated and Native
   only toggles and the four orders each narrow or order what is listed and
   never change an engine summary. A value (scenario 13) reads by its type,
   its exact digits in its hover, its details and the Exact column; not
   recorded is italic with an Exact 0; a picked observation states its
   operator instance, its position in that instance's metrics, its labels in
   order, variant, MetricType and category and the summary it belongs to.
   ⌘F and `/` (outside a text field) focus the shown view's search. Then
   Plan and Profile (scenario 14): Show in Plan selects the same operator on
   the Executed Map, and its quick look's "See all N in Profile" selects it
   in Profile again; on a Run whose Executed Map is cut at its node limit
   (more than 2,048 operators), the Map says how many operators it did not
   draw, an operator past the limit is marked "not in Map" in Profile, and
   its Show in Plan reaches Plan, which says it did not draw it; on a Run
   whose Executed Raw text passes 1 MiB, the end of Raw states its limit, its
   full length and the operator it was cut in, and leads to Profile. Check
   Profile at 980×680 with both Side Bars open, at 400×270 and in a split
   Pane below 760px (the tree over the inspector; tables scroll sideways in
   their own scrollers, never the page; a tree row's reading gives way whole,
   its rows first, then its summed time, keeping its share, and the tree's
   foot keeps its count; no text is cut, and each keeps all of it in its
   hover), in light, dark and system appearance.

   Then the keys and the **Query** menu ([#658](https://github.com/prisena/prisena/issues/658);
   not yet accepted natively): with the caret in the SQL editor, ⌘↩ starts
   exactly one Run per press (one Run Tab, one number) and inserts no line; it
   does nothing on a Run page or while a `/* prisena-test:hold */` Run waits or
   runs. ⌘. cancels that held Run from the editor page and from its Run page,
   and moves no focus. With the Runs menu, the binding help or a Run Tab's
   close confirmation open, ⌘. closes it as Escape (the confirmation keeps the
   Run running) and ⌘↩ starts nothing. Type `SELECT d` so the SQL editor's
   completion list opens: the first ⌘↩ (or **Query › Run**) closes the list,
   starts no Run and inserts no line, and the next ⌘↩ runs `SELECT d`; ⌘. and
   Escape close the list too. A word typed out in full leaves no list open:
   `SELECT * FROM data` runs on the first ⌘↩, and
   `SELECT * FROM data ORDER BY trip_id DESC`, whose `DESC` still offers
   DESCRIBE, on the second. With the list open, ⌃- and ⌃⇧- and the mouse's
   side buttons still go Back and Forward, and the list does not come back
   with the editor. While the held Run runs, ⌘. or **Query › Cancel Run**
   first closes an open list, then cancels the Run; with the caret scrolled
   out of view the list is parked out of sight and takes no key, so ⌘. cancels
   at once.
   During Japanese or Chinese IME composition in the SQL editor, ⌘↩ and ⌘.
   go to the input method. On a succeeded Run, ⌘1, ⌘2 and ⌘3 show Results,
   Plan and Profile as its evidence Tabs do; ⌘F and / (/ outside a text
   field) focus the shown view's search
   (the Plan Map's, or Profile's Operators or Observations search). The Query menu sits
   before Window; its entries follow the active Tab (Run only on an idle editor
   page with SQL, Cancel Run only while a Run waits or runs, Results/Plan,
   Edit SQL and Use this SQL only on a Run page that offers them; Results,
   Plan and Profile only on a Run page with delivered evidence) and choosing
   one acts like its key, in the frontmost window.
   Repeat in an Editor Window: its keys and the menu act on its own active
   Tab, never the main window's. Confirm the keys reach WKWebView (no beep, no
   second Run from the accelerator) and that choosing a menu entry with the
   pointer acts exactly once.
5. Choose **Data generator**, generate at least one TPC-H table as Parquet
   into a disposable folder, then open the published file and query it.
   Confirm cancellation and Window-close both drain the task without
   publishing a partial batch.
6. Change Query Engine's Executor threads from 1 to 2 and 4 in Settings;
   Query after each change and inspect each Run's frozen settings and plans.
   Revisit the earlier Run to confirm its settings stayed frozen. Check this
   settings row in light, dark and the minimum Window. Exercise multiple
   legal Sessions in owning Windows to verify queued rotation; an Editor
   Window is not another owning Window.
7. Change the per-plugin Worker Query memory reservation/execution capacities
   between empty (unlimited) and finite values. Check prompt target ACK,
   effective/draining status with accepted queued/running work, rejection of
   new Queries during drain and activation after cleanup. Refresh the explicit
   reading, verify each Run keeps its frozen cohort/limits/weight, and use
   legal Sessions in owning Windows for weighted waiting. Exercise resource
   refusal and recovery; check the new rows/card in light/dark, minimum Window
   and keyboard focus. Native resource pressure that cannot form reliably is
   not passed merely because a Host probe or Browser Mock covers it.
8. Move and resize the main window, move a Tool (for example Properties into
   the Panel), resize a Side Bar and the sash between the Explorer and the
   Outline, set the Quick Look's colour, range and
   numbers, the Plan's view and its map's zoom, the metric profile's order,
   the Preview metadata rail and a Bytes page's Binary and File offset, then
   quit and relaunch. The window opens where it was, the
   Welcome opens with every Region closed, the first file opens the remembered
   layout with its stacked Views' heights, and every control shows the
   remembered choice. A torn-off Editor
   Window starts from that layout but changing its own leaves the remembered
   one alone. Delete or corrupt `workbench-state.json` in the application-config
   directory and relaunch: the defaults return (the Outline under the
   Explorer, Properties alone on the right) and the next change replaces the
   file; a schema 1 file from an ADR-0173 build, or a schema 2 file from an
   ADR-0174 build, keeps its placements and sizes and gains the Selected
   bytes Tool right after Physical entries. A schema 1, 2 or 3 file loses the
   Run Result View — its Region's first remaining View becomes active where
   Run Result was — keeps every other placement, size, collapsed View and
   choice, and is rewritten as schema 4 by the next change; a build from
   before ADR-0182 leaves a schema 4 file untouched (ADR-0173, ADR-0174,
   ADR-0178, ADR-0182).
9. Drag every boundary (ADR-0174): each Side Bar and the Panel past the former
   420px stop until the Editor keeps 220px, below half their minimum to close
   them, and back out from the window edge; the sash between stacked Views past
   a View's minimum and across a collapsed View; an Editor Split to its 220px
   Group minimum and the Preview metadata rail to the rows' 180px; double-click
   each to reset. Drag a View's header up and down its Side Bar and into the
   other: the half of the View it lands beside lights up (a collapsed View's
   edge), its image follows the pointer, and a release beside itself changes
   nothing. Shrink the main window and an Editor Window to 400×270: the
   Side Bars yield, the title bar keeps the Command Center glyph centred, the
   Status Bar clips, and nothing scrolls sideways.
10. Check the WebView and native application console/logs for errors.
11. With the development line off, exercise ordinary Performance dialog and Help
   submenu: Record 60 Seconds, Record Until Jobs Finish, Stop, Watch and Save Last
   30 Seconds. Run Open/Query/Preview/Generate and fail/cancel cases; check that
   successful results and acknowledgements remain unchanged. Verify another owning
   Window cannot control/read/export this capture and an Editor menu routes to its
   owner. Check actual 60/600-second cutoffs, one-second flush and late Job exclusion.
   Save Watching to Frozen, keep watching, cancel NSSavePanel, discard/expire Frozen
   and confirm Watching continues. Preview and copy the bounded prefetched summary;
   save one JSON via NSSavePanel, inspect private 0600 mode, scan all bytes for planted
   path/SQL/value/error/ID/PID/label/date sentinels. Check failures leave no temporary
   files and preserve Frozen. Check keyboard/Escape, light/dark/system and the
   minimum window layout (1080×700 when it passed; 400×270 since ADR-0174).
   Passed on 2026-10-07 for the normal and explicit profiling
   builds and the development line; see the
   [native record](research/observability-native-acceptance-20261007.md). Real
   spawned Worker tests and Browser Mock cannot satisfy this step.

Select additional cases by the changed ownership/behavior from what the plugin
guide lists as [not verified automatically](PLUGINS.md#checks) — Worker
loss/Retry, concurrent Tabs and Windows, the Channel transport — plus
layout/theme matrices and credential-vault flows
([`CREDENTIAL_VAULT.md`](CREDENTIAL_VAULT.md)), and state any omissions rather
than relabelling an older report as fresh. The earlier startup and frontend
regression checklists are archived under [research](research/) as historical
inputs.

## Query inventory freezer verification, 2026-10-17

The [inventory verification record](research/query-evidence-inventory-acceptance-20261017.md)
binds post-destruction metric tests, a real DataFusion/frontend decoder seam
and a native V2 Query regression to `15463451`. The inventory helper is not
yet used by Query Jobs; this adds no complete-capture or transport acceptance.

## Query editor responsive presentation, 2026-10-17

The [Browser Mock responsive record](research/query-editor-responsive-browser-acceptance-20261017.md)
binds the editor's minimum-size, own-width thresholds, short split scrolling,
completion/undo and appearance checks to `23246d5a`. Refusal and lost-Session
checks used presentation fixtures. This is frontend evidence; it adds no
native acceptance and does not cover the future Run page. Its dated
addendum records what the review of #669 found it overstated, and the
real-browser regression page `tests/browser/query-editor-give-way.html`
that the follow-up added (see `tests/browser/README.md`).

## Run evidence Tool Dock working-tree smoke, 2026-10-21

The uncommitted working tree based on `cfa668b0908f` was checked with the
debug native app and a real Open of `test-data/prisena-demo.parquet`. The
default Query succeeded over 6,000 rows, retained 500 rows, delivered four
plan phases and 42 metric observations. Results appeared in the bottom
Panel and the Executed Map's selected `DataSourceExec` appeared in the right
Plan operator Tool. Closing the Panel cleared the Results control's active
state; clicking that same Results address reopened it. Profile remained
central while Results was revealed, and both readings survived switching
to the File Tab and back. The development performance line was on. Browser
presentation checks covered system, light, dark and the 400×270 viewport.
This is a focused working-tree check, not commit-bound acceptance of the
complete workflow above.

## Run page views, 2026-10-17

The ADR-0182 slice (Run page views, retired Run Result Tool, schema 4) was
checked in the Browser Mock at 1280×800, 400×270, light and dark, with the
automated gates; this is frontend evidence only. The Mock found and the
change fixed three defects: the stacked Plan quick look took the whole
height from its Map below 620px, Show in Raw located no operator because
DataFusion labels end in a line break, and the Profile Tab's count was cut
off in a narrow Pane. Not checked: an Editor Window (the Mock opened none),
remote sources, and every native step — the native app, a real Query and a
remembered schema 3 `workbench-state.json` read as schema 4 are owed by the
step 4 and step 8 checks above.

## Query Run lifecycle smoke, 2026-10-17

The first two Query redesign slices (#664 and #665) were exercised through
WKWebView on `be3c3a49`, using an isolated `tauri build --debug` app with
`build-configs/parquet-development.json`, its bundled Worker and the tracked
`test-data/prisena-demo.parquet`. The development performance line was off.
These checks cover the implemented lifecycle and Tab organization only;
ADR-0180's complete capture, ADR-0181's segmented delivery and ADR-0182's
Results/Plan/Profile pages remain subsequent work.

Observed in the native app:

- `SELECT count(*) AS total FROM data` returned 6,000. Accepted Runs opened
  their numbered Tabs; the editor kept its draft. A held Run could be canceled
  from the editor's single Cancel and retained its canceled Tab. Injected
  execution failure and an unknown-column planning failure each retained their
  own failed Run and number without changing earlier evidence.
- With metrics off, the count still returned 6,000, all four plan phases
  remained and the Executed Map stated no metrics. The choice followed the
  Session when its File Tab was closed and restored through Edit SQL.
- Edit SQL and Use this SQL activated the editor's actual Window; the Runs
  menu's Go to activated a detached Run's Window. One Undo restored
  `SELECT 42 AS draft`, including when a File Tab had been moved on Overview
  and its child Window mounted the SQL editor for the first time.
- Declining a pending Run's Close kept it running; confirming canceled and
  closed it while retaining its record. Closing an Editor Window containing
  a held Run returned that Run to the main Window, still running, without
  asking or canceling it.
- Terminating this app's exact Worker failed the held Run and disabled its
  File's live reads. An ended Run still showed its retained Plans and result
  of 6,000. Retry advanced to a fresh Worker epoch without reopening a File;
  Reopen carried the held draft and metrics-off choice into a new Session
  with no Current Run or Runs menu. An old Run's Use this SQL reached that
  successor editor.
- A new Run followed its Session's pinned Run in the strip. The Session's
  Close All counted and closed only its unpinned Run, retaining the pin and
  another Session's Tabs. The pin followed a move to another Editor Window;
  manually closing that Window still closed the ended pinned Run. Closing
  the Current Run's Tab left its Current Run line and record.

Worker-loss testing exposed an event-order defect: the terminal Job's typed
`workerEpochFailed` could arrive before the directory and bypass the canonical
`workerLost` presentation. `dd773b3b` fixes that classification while preserving
native details and keeping directory-first terminal snapshots immutable. Both
orders have a deterministic Query/reducer regression; the parent PR's complete
1,958-test Bun suite and frontend build pass. The rebuilt native package at
`dd773b3b` passed the final Worker-loss replay: a fresh held Run failed with
the canonical recovery guidance, and its expanded Failure details explicitly
stated `workerLost (worker-epoch)`. The combined second-slice branch also passed
all 1,971 Bun tests and its frontend build. This accepts the implemented slices
within the observed scope above, not the later redesign or a release.

Queued admission, quitting with a held Run and all of #656's later metrics,
delivery, shortcut and responsive scenarios are not signed off here. The
100-closed-record boundary is unit-tested. Light/dark/system and the 400×270
scrolling context menu were also checked in the Browser Mock, as presentation
evidence only.

## Query actual execution root smoke, 2026-10-17

PR #667's native application was built at `595bd71a` with the development
Parquet selection, the bundled Worker and the tracked demo file. The later
`1fa01701` change moves TypeScript-only declarations and changes no emitted
runtime code. The development performance line was off.

Observed through WKWebView:

- `SELECT * FROM data UNION ALL SELECT * FROM data` succeeded with 12,000
  output rows, 500 retained rows, 24 output batches and four plan artifacts.
  The Executed Profile showed `CoalescePartitionsExec` as operator 1 with
  `output_rows 12000`; its child was `UnionExec`. Planned Raw still started
  with `UnionExec` and retained its two scan children.
- The same statement with Collect metrics off again returned 12,000 rows
  and four plan artifacts. Its Executed Map retained Coalesce, Union and both
  scan operators, each explicitly without metrics.

This verifies the actual-root correction in the current V2 path. The new
standalone freezer and decoder were checked separately with unit tests and
an actual four-partition DataFusion export (5 operators, 294 observations,
33 summaries, 77,979 bytes), decoded at 1-byte, 127-byte and 1-MiB boundaries.
They are not yet called by Query Jobs; these checks do not claim a terminal
barrier, Capture Outcome, configured budgets or segment delivery.

## Query prepared-owner lifecycle smoke, 2026-10-17

The native app and bundled development Parquet Worker were built at
`da781e75`, with the performance line off and the tracked demo file. This
checks the production preparation/drain split, with current V2 results.

Observed through WKWebView:

- A self-join on `trip_id` with `count(*)` returned 6,000.
- `SELECT CAST(note AS BIGINT) FROM data` retained its failed Run with
  `queryExecutionFailed (datafusion)`. An unknown-column statement retained
  its separate planning failure with the existing table/column guidance.
- A real three-way Cartesian aggregation entered Running and could be
  canceled from its Run page. It retained a Canceled Run without Results;
  `SELECT 7 AS after_cancel` then succeeded on the same Session and returned 7.
  This cancellation exercised the engine, not the development hold control.
- The self-join with Collect metrics off again returned 6,000 and four plan
  phases. Executed Map retained HashJoin, Repartition and the other operators
  without metrics; Profile was unavailable as expected.

Unit-level production-path checks separately retained a real HashJoin plan
with live reservations and consumers until explicit owner retirement, then
proved the account and registrations empty. Real Host/Worker tests exercise
success, execution failure, cancellation and owner close after root execution
starts: nested tasks finish before terminal publication and the next permit.
These checks establish ownership and teardown behavior, not a new terminal
barrier, Capture Outcome or complete metric capture.

## Persisted high-refresh release support, 2026-10-10

This change is based on `afb5f67f` plus the working implementation of ADR-0176.
The debug-only records below remain historical evidence for their own builds.
The current policy is present in development and release builds and is owned
by the native Settings document, not an environment variable.

Automated verification passed: 1,806 Bun tests; 831 Rust workspace unit/doc
tests, with 20 deliberately ignored; workspace format and Clippy with warnings
denied; frontend production build; wire generation; plugin/mark drift; and all
six frontend selection profiles. The production profiles exclude the Browser
Mock recordings and development status line. Native policy tests cover absent
interfaces, readback failure, exceptions, verified/unconfirmed rollback, fresh
system defaults, inherited/shared preferences, revision/attempt replacement,
window retirement and monotonically ordered policy observations. Settings tests
cover absent/false/null compatibility, durable reload, stale-revision rejection,
reset, portable import/export and backup recovery. All ten Worker feature
combinations and six spawned-Worker tests passed. One stale test still expected
the explanation removed by ADR-0175; its assertion now expects the intentionally
empty notes while retaining all row/column semantics. These tests do not replace
the actual native runs recorded below.

Two issues found during completion were reproduced and fixed: an old
same-revision broadcast could replace a newer policy check, and a successful
retry of an unchanged saved choice did not invalidate a previously sampled
cadence. Native observation sequences order checks independently of message
arrival; successful retries re-sample active diagnostics without adding a
native listener or an idle frame loop.

Browser presentation passed in light, dark and system appearance, including a
400×270 viewport, keyboard Space/Tab, Restore and Refresh. The narrow view
remained horizontally bounded and its setting/status could be reached by
scrolling or keyboard focus. Browser Mock correctly displayed native status
as unavailable. These are frontend-only checks.

### Native findings and final component checks

The first release candidate was an optimized Host and Worker with the bundled
production frontend (`tauri://localhost`, capture metadata `buildProfile:
release`, `debugAssertions: false`). It showed 17,000 µs callback reference
with the default and 4,000 µs after enabling; a cold restart retained the saved
true choice. Real Parquet Open, Preview, read-only Query and a new Editor
succeeded. Preview's vendor column dragged 160→200 px, and the bottom Panel
220→320 px. Captures were exported through NSSavePanel with private 0600 mode.

That candidate's live-switch acceptance **failed**: after saving off, both an
existing Editor and the owner still sampled 4,000 µs. A minimal native page
also stayed at 60 rAF/s after enabling. A temporary native-only probe confirmed
fresh default=true, On target/readback=false and Off target/readback=true;
there was no wrong saved value, missing Editor or failed setter. Restarting
that minimal page with true saved produced about 239 rAF/s. The observed
behavior, consistent with upstream scheduling/animation-rate caches, is why
ADR-0176 uses `nextLaunch`. The temporary logging code was removed. The earlier
release measurements are diagnosis, not acceptance of the final boundary.

The final native component bundle is `Prisena Refresh Timing Final.app`,
identifier `app.prisena.high-refresh-timing-final-20261010`, Host SHA-256
`0d9511ae76e3a04f0c28a086fd09d94bf20d43aea0fd8d7b4cd367135b0b18a5`.
It uses the same final native code with a test-only development frontend;
it is not the final release-app acceptance. The wrapper runs real native
settings commands and refuses to sample in Browser Mock. Its underlying
measurement TSX remains unchanged at SHA-256
`29bf7c3e7f197122a60b11e72d9807b989ae20cc2581dde198d9c38c3aa0ed3a`.
There is no development status line or additional frame loop. Each measured
arm is three seconds after a 5.25-second preparation; no AX/DOM reads or builds
ran during these arms. Dataset: 50 rows, 15 columns, 12 whole visible rows,
1440×920, scale 2. All rows below had zero hidden/focus-loss/overflow flags.

Saving on returned `restartRequired`; saving off again returned `applied`;
saving on once more and cold restarting returned `applied`. The same window
was moved with the native Window menu among actual displays:

| Display / condition | Idle rAF/s / max gap | Scroll rAF/s / max gap | Scroll React / cell renders |
| --- | --- | --- | --- |
| 32X1UE META, 240 Hz | 239.667 / 7 ms | 235.686 / 16 ms | 30 / 11,385 |
| Odyssey G7, 165 Hz | 165 / 7 ms | 164.169 / 18 ms | 30 / 11,385 |
| Built-in Retina | 120 / 10 ms | 119.721 / 18 ms | 30 / 11,385 |
| Back to 240 Hz, following Minimize and Window-menu activation | 239.920 / 5 ms | 235.333 / 20 ms | 30 / 11,385 |

The first 240-Hz scroll processed 694 scroll events, made 707 assignments and
moved 0→1,215 px. This closes the earlier missing post-optimization native
component sample: row reconstruction is no longer proportional to every pixel
scroll event. It does not turn the historical measurements into a controlled
whole-Workbench/compositor or energy comparison, or promise sustained 240 FPS.

The final release package has been built and locally ad-hoc signed under
`app.prisena.high-refresh-release-20261010`; its optimized Host SHA-256 is
`ab6de367a8c994542d66dd50a8ace1badea97686268bca06ef2b6c4edc19042a`,
and its Worker is
`7b1f378655a51ba69ff7012221159b8f5ac55f3fdbb4b8e815c6864fdd64789e`.
After unlocking, the final Release app completed both cold-start directions.
Saving true displayed Restart required; Refresh kept that state. A full quit
and relaunch then sampled a 4,000-µs callback reference. Restore default saved
false as absence, displayed Restart required, and another full quit/relaunch
sampled 17,000 µs. Both NSSavePanel exports identify `buildProfile: release`,
`debugAssertions: false` and the normal production frontend; both files are
0600. Their SHA-256 values are respectively
`3c004e7529e75350ac51358f1e1be1691ae4b4f437d1fd8528fc2f5f3799f84d`
and `53904ddaffbbacc87f68a3252886cf6a31e507856cf5ddfcc488c09fea493cc0`. The final component's Off restart also passed:
60 idle rAF/s (19-ms maximum gap), 60.193 scrolling rAF/s (27-ms maximum), with
no hidden/focus-loss/overflow flags. No compile or AX reads ran inside its arms.
Native minimum-window presentation passed using a separate optimized
`Prisena High Refresh Minimum.app`, identifier
`app.prisena.high-refresh-minimum-20261010`, with the same source and production
frontend. Its Host SHA-256 is
`5aa5123e809b77def9e30390e10a4a87990d193114c18f1ae98a7222747af7ec`;
the Worker hash is unchanged. Only that isolated app's AppKit frame preference
was prepared as `100 300 400 270 0 0 2560 1440 `. Normal Prisena and the main
acceptance app's frame preferences were not changed. The native screenshot
measured 800×540 pixels at scale 2, confirming a real 400×270 window, not a
browser viewport emulation. Settings search reached the high-refresh row;
System, explicit Light and Dark were visually checked. The checkbox and
After restart badge remained visible, vertical scrolling and keyboard focus
reached the lower controls, Tab showed a visible focus ring on Refresh, and
Space toggled the focused checkbox in both directions. Restore default and
saving the startup choice canceled Restart required. The test app was returned
to System appearance and default refresh policy, then quit. Automated boundary
drags did not establish a resize and are not counted as passing evidence.

The local release high-refresh functionality and its remaining native
presentation checks are complete for these source/binary bindings. The energy,
physical-60-Hz-display and distribution exclusions below remain separate.

Source binding: base `afb5f67f` plus SHA-256
`381c5b54d2e46fd459fe34c6b5e887447ae76edcfaaa98c6e719874ed6293d95`
over sorted repository paths, NUL, bytes, NUL for tracked/non-ignored files
under `src/`, `src-tauri/src/`, `crates/`, `plugins/`, `schemas/`, `scripts/`,
`build-configs/`, plus root Cargo manifests/lock, Bun lock/package manifest,
Vite/toolchain config, and the Tauri manifest/build/config files (661 files).
The sorted path manifest is retained in the ignored local acceptance directory.

Power was AC, `powermode 0`, with the 240/165-Hz external displays online.
`sudo -n powermetrics` required an administrator password, so there is no
quantitative energy result. No physical 60-Hz display or App Store/distribution
acceptance is claimed; private-API compatibility remains a macOS-update gate.

## High-refresh experiment, 2026-10-09

Scoped native verification of the debug-only
[high-refresh experiment](BUILD.md#native-high-refresh), based on
`3b9d7072` plus the uncommitted implementation. This is callback scheduling
evidence, not compositor FPS, an energy baseline or release acceptance.

The native Host was built with an isolated application identifier and the
development URL `http://127.0.0.1:1436/`, then copied into local ad-hoc-signed
On/Off test bundles. Their distinct LaunchServices identifiers end in
`refresh-probe-20261009.on` and `.off`; `LSEnvironment` sets the experiment to
`1` and `0`, respectively. Both embedded URL and configuration identifier were
verified before launch. Earlier ambiguous shared-identifier launches are
excluded. The development status line was on throughout. macOS was 27.0.1
(26A434), Apple M2 Max, with the main external display configured at 240 Hz.

| Case | Observed result |
| --- | --- |
| Default, empty native Workspace | 60 rAF/s; p95 17 ms; max 17 ms in the recorded one-second reading |
| Experiment, empty native Workspace | 240 rAF/s; p95 5 ms; max 6 ms in the recorded reading |
| Experiment, real `test-data/prisena-demo.parquet` | Native picker Open succeeded; the default read-only Query produced a retained Run; subsequent reading returned to 240 rAF/s |
| Experiment, independent Editor | Move into New Window retained that Run and its result; Editor reading was 240 rAF/s, p95 5 ms, max 8 ms |
| Frontend presentation | Browser Mock light/dark at 1080×700 retained the leading rAF count with ellipsis and full tooltip; System restored. Browser observability fixture passed all 13 checks with no console errors/warnings |

Native source binding: SHA-256
`890edcf3d95800977014b81cdfbd9c0954c5b7f9deb46f9ec9fbe4a58f5e821a`
over sorted UTF-8 repository paths followed by NUL, file bytes and NUL for
`src-tauri/Cargo.toml`, `src-tauri/src/{host,lib,webview_frame_policy}.rs`,
`src/diagnostics/{devStatusLine,frameStats}.ts`, `src/i18n/en.ts`,
`src/performance/webviewPerformance.ts` and `src/types.ts`.
The signed On/Off Host SHA-256 values were respectively
`7f65416171342914f9b2da3ca2a7e868c05b963104ed4690fa00b6c9b472c1ca` and
`33fbde938ec42949729de339b1e3ab9af030a25aba5435eafb16263c7396d3fd`;
their Worker was `6bd2f04f4e18641a3ad6d9a059ce036779bad718fdf724e7772f9e775b9eb2b0`
(build `84811fb1204a23dc`, `parquet`).

Automated checks passed: frontend build and Bun suite (the icon test required
an unsandboxed retry for Xcode services), Rust workspace tests (807 passed,
20 ignored), workspace format/Clippy, wire/plugin/mark drift checks, and a
locked release Host check. The nine frame-policy unit tests cover real
Objective-C message dispatch and unavailable, no-op, exception and rollback
paths using Foundation test objects. Local-server Rust tests required an
unsandboxed run. Browser and synthetic timestamp tests are not native evidence.
Cross-screen movement, 120/165 Hz native displays, async-created additional
Workspace Windows, sustained scrolling/dragging performance, energy use,
native theme/size matrices and distribution remain unverified in this run.

Follow-up preparation on 2026-10-09, based on `479c8459` plus this implementation:
four additional frontend boundary cases verify the 19/20-positive-interval
reference threshold, duplicate timestamps, clock reversal and integer-millisecond
quantization at 120/144/240 Hz. All 27 development-status tests passed; no new
production defect was found. A fresh isolated debug Host/Worker bundle was built
for the remaining native cases, but those cases were **not run**: the display
inventory reported both connected displays asleep. This preparation adds no
cross-screen or stability acceptance and does not change the debug-only scope.

### Resumed native checks, 2026-10-09

After the owner unlocked the Mac, the prepared `479c8459`-based debug bundle
ran under the isolated identifier `app.prisena.refresh-followup-20261009`,
with the experiment and development line on. Its Host SHA-256 was
`33cfb215f17ef5834f4a05c6063584f4e0c1c3425d186460856777199dfd4e26`;
the Worker was the same `6bd2f04f…` / `84811fb1204a23dc` build above. Native
window-menu actions moved the same Workspace among the three actual displays.
After at least ten seconds at each destination, the recorded one-second
callback readings were:

| Destination | rAF/s | p95 / max interval |
| --- | ---: | ---: |
| 32X1UE META, configured 240 Hz | 240 | 5 / 5 ms |
| Odyssey G7, configured 165 Hz | 165 | 7 / 7 ms |
| Built-in Retina display | 120 | 9 / 16 ms |
| Back to 32X1UE META | 240 | 5 / 9 ms |

Open Folder first bound disposable Root A, then opened a different Root B
from that bound owner. The native Window menu contained two owning Windows,
the new window named Root B and read 240 rAF/s, and closing it returned to
Root A. This exercises the async-created local-owner path; the remote path
was not exercised.

Real Parquet Open, Preview and the default read-only Query passed. Four
two-page Preview scroll gestures alternated down/up without losing the
table, and a pointer drag changed the Panel height from 220 to 320. The
scrolling observations included 191–214 rAF/s and 91–109 ms maximum intervals,
then returned to 239–240 rAF/s when idle. These GUI-automation samples include
accessibility inspection overhead and do **not** establish sustained smooth
240-Hz rendering or attribute the long intervals to a particular module.

This run exposed a diagnostic reference issue: a stable 240-callback reading
could have a 3-ms lower-decile reference and count ordinary 5-ms intervals as
relatively long. A synthetic 3/4/4/4/5/5-ms cycle reproduced it before the fix.
The reference now uses the bounded recent median; regression cases retain
4 ms and count zero such intervals, or one when a 9-ms interval is inserted.
The updated frontend was then checked in the native app and after a cold
restart. The final implementation source digest, using the path/byte recipe
above, is `d2edbb76a7fe508cc27f932cbf2b2fb302e236d193fbe57dae0765c528e5fa63`.
All 55 focused development-status/WebView-observability tests and the frontend
build passed. Rust/native policy code did not change in this follow-up.

A reveal attempted after Vite's source hot reload failed with the existing
Editor-open error; that attempt is retained as a failure, not acceptance.
After cold restart, moving Run 1 revealed `editor-1&warm`, then moving its
File Tab revealed the replacement `editor-2&warm`. Both retained their Tab
content and read about 120 rAF/s on the built-in display. The second Editor
was minimized; subsequently opening the fixture again presented that same
Editor with an additional File Tab and a visible 120-rAF/s reading. This does
not prove ordinary Window-menu/Dock restoration or file-open deduplication.
Explicit Light and Dark were visually checked at the Editor's 1080×700 size.

The desktop locked again before the remaining native cases finished. A resize
gesture did not establish the current 400×270 native minimum, so that size,
ordinary Window-menu/Dock restoration, column-width dragging, energy use and
distribution remain unverified. The final attempt to restore the isolated
test app's System theme was blocked by the lock; no system-wide or normal
Prisena appearance setting was changed. Test processes were cleaned up. The
experiment remains opt-in and debug-only; no release or persisted product
setting was added.

### Editor reload and scroll fixes, 2026-10-09

The subsequent fix pass remains based on `479c8459` plus the working changes.
The Editor regression first failed in the real native directory/MockRuntime
seam: a replacement owner document could not reserve a new warm Editor while
the previous document's warm slot remained registered. The native owner now
retires only its old Editors at Wry's `Started` page event (`didCommitNavigation`
on the pinned Cocoa adapter). Foreign owners and the replacement document's
new warm Editor at `Finished` are covered by passing tests.

This was also verified in the actual native app, not only the mock runtime:
`Prisena Reload Probe` (isolated `app.prisena.reload-probe-20261009`, Host SHA-256
`fd0b2a71b057364b15189b65c34513b4155bf9b9eafc1284e97fc70967d51fd4`)
opened the real fixture while a warm Editor was prepared. A temporary Vite
entry-file comment triggered a genuine full owner reload, clearing the old
File Tab. Open and the default Query then succeeded again; moving the Run
presented `editor-1&warm`, and moving the remaining File presented replacement
`editor-2&warm`. The first visible Editor read 239 rAF/s. The temporary comment
was removed after this test app quit. No debug probe remains in the entry file.

For timing attribution, a separate native `Prisena Scroll Probe` loaded the
production VirtualTable test page with illustrative 50-row/15-column data and
12 actually visible rows, at 1440×920 with scale 2. Its Host SHA-256 was
`b58a22cd74020522cbfb269562def6be4b53022c404c7aaa8afbecacbfba1217`.
The frozen measurement fixture's TSX SHA-256 was
`29bf7c3e7f197122a60b11e72d9807b989ae20cc2581dde198d9c38c3aa0ed3a`.
Each arm sampled three seconds after a 5.25-second preparation interval.
The app used WebKit/605.1.15, reported its native bridge present, remained
focused/visible, and overflowed no buffers. These are component/scheduling
measurements, not Worker, full Workbench or compositor measurements.

| Pre-optimization condition | Idle rAF/s / max gap | Scroll rAF/s / max gap | Scroll work |
| --- | --- | --- | --- |
| No AX reads during sampling | 240 / 7 ms | 239.667 / 11 ms | 718 events, 717 React renders, 273,825 cell renders; 0→1,214 px |
| Second no-AX sample | 240 / 9 ms | 239.427 / 14 ms | 718 events, 717 React renders, 273,735 cell renders; 0→1,215 px |
| Repeated full AX reads overlapping both arms | 189.911 / 54 ms | 208.458 / 56 ms | 622 events, 617 React renders, 235,635 cell renders; 0→1,215 px |

The AX arm recorded 28 request start/end timestamps. Reads covered the idle
and scroll intervals; idle performed zero React renders and still developed
54-ms gaps. This establishes inspection interference but does not fully
attribute the earlier full-Workbench 91–109-ms gaps or prove a 240-Hz SLA.
An earlier attempted AX arm started its reads after the sample ended; its
measurements are the second **no-AX** row above, not evidence of interference.

The table optimization addresses independently observed redundant rendering:
exact offsets stay in the viewport/ref, while React state changes only when
the virtual row window changes. The real DOM regression failed before the
change (eight micro-scrolls rebuilt 2,280 cells), then passed with zero cell
reconstructions. All 15 scroll-contract and nine existing focus checks passed.
All 19 existing grid-observability checks passed on two repeats, one with no
intermediate DOM/AX inspection. One earlier geometry-read assertion failed but
did not recur with temporary stack instrumentation; no specific caller was
established and the assertion was not weakened. That instrumentation was removed.

The locked desktop blocked the final native post-optimization timing run. A
browser timing attempt made while locked also developed large **idle** gaps
with no React renders, despite its page focus/visibility flags remaining true;
it is excluded from before/after performance claims. The native timing table
therefore deliberately contains pre-optimization measurements only.

Automated verification passed: 1,787 Bun tests, 812 Rust workspace tests
(20 ignored), frontend build, workspace format/Clippy, wire drift check and
the locked release Host check, plus the real browser regressions above.
The focused fix-source digest is
`3a04941f950124ff3e307bb6428fdd3ba578bbb29f5cf170e1f758c23ca6482b`,
using the same path/NUL/bytes/NUL recipe over
`src-tauri/src/editor_windows.rs`, `src/components/table/VirtualTable.tsx`,
`tests/editor-window-warm-races.test.ts` and the HTML/TSX pairs for
`tests/browser/grid-scroll-performance` and `tests/browser/virtual-table-scroll`.

## Historical evidence

The [#596 resource-policy review attempt](research/plugin-followup-resource-policy-native-acceptance-20261005.md#596-复核后的新配对与桌面检查) binds a newly paired app to clean `3ec7f7333b3a85e09664402009dc2e8dbdef8496`. The console check at `2026-10-05T20:46:26.023755+08:00` was locked: every native case was **not run in that attempt**. The 17:36 attempt and old bindings remain in the report. Compatible spawned release Workers establish that CPU cancellation followed by same-Session sourceChanged also occurs before B2; this is [Host-path baseline evidence](research/plugin-followup-resource-policy-cancel-baseline-20261005.md), not native acceptance or same-Session recovery.

The [#596 actual native run](research/plugin-followup-resource-policy-native-acceptance-20261005.md#actual-native-acceptance) at 21:06–21:45 CST uses the same review pair, checkout `735c8de5` (docs-only difference from clean build source `3ec7f733`). Inspection, Query/initial Plans/Arrow, frozen resources, valid/invalid settings, explicit Refresh, two owning Windows with grandfathered/weighted waiting, real shared exhaustion and same-Session error recovery, generation/DuckDB/nation/cancel/Window-close cleanup and native light/dark/1080×700/focus passed within the recorded scope. Real CPU cancellation did not form; dedicated Inspector and some repeated detailed Run pages were not opened. These gaps and the pre-B2 CPU-cancel/sourceChanged limitation remain explicit. Native plan capture warnings are preserved. Own processes/1442/caffeinate were cleaned; formal metadata/debug/fixtures remained unchanged.

The [#596 focused console acceptance](research/plugin-followup-resource-policy-native-acceptance-20261005.md#focused-console-acceptance) at 22:05–22:19 CST closes native smoke item8 using an independent normal dev Host from clean `9c4e57a1` with debug assertions enabled and the exact previously verified Worker. The real dedicated Web Inspector Console was opened with empty search and All/Errors/Warnings filters; Errors was empty, while 32 Tauri missing-callback warnings across four IDs are preserved and remain unassigned. Actual COUNT, planning failure retaining Runs, hold cancel/same-Session SELECT2, resources null↔256MiB/4units with Refresh/frozen evidence, real shared exhaustion/same-Session COUNT, and individually opened k2/k4 Plans/Arrow passed. Earlier full native scope remains bound to its own optimized pair. The 21:54 locked preparation is historical NOT RUN. Native real CPU cancellation and other reported omissions remain explicit; Restore1 detailed pages were not repeated. Own Host/Worker/Inspector/1444/caffeinate were cleaned and formal metadata/debug/fixtures remained unchanged. B2 implementation and this scoped native acceptance are complete for Lead's final #596 review; this record does not assert a merge.

The [2026-10-05 follow-up phase 4 verification](research/plugin-followup-phase4-native-acceptance-20261005.md)
records native Open and metadata COUNT/narrow/full Queries with their real
Plans on the independent `cf087f5d` paired debug app (production code
`3b271014`, checkout `ce2ec372`). Results/schema labels and the statistics
count plan matched; logs and quit were checked. This is the scoped helper
regression pass; phase 3's full workflow remains separate evidence. Remote,
other UI flows, release and dedicated Web Inspector console remain untested.

The [2026-10-05 follow-up phase 3 verification](research/plugin-followup-phase3-native-acceptance-20261005.md)
records a fresh isolated debug WKWebView pass at `628f1172`, using the paired
`5ec62084` binaries (production code `18bc9b2a`). Open, Page detail, Preview,
data/metadata Query with the actual count plan, Plans/Arrow, completion,
failure/cancel/recovery, Generate with independent DuckDB readback and nation
reopen, generation cancel and Window-close cleanup passed. Earlier locked-screen
attempts ran no interface case. Real remote credentials, multi-Window/theme,
release and dedicated Web Inspector console checks remain outside this pass.

The [2026-10-04 follow-up phase 1 verification](research/plugin-followup-phase1-native-acceptance-20261004.md)
is the native pass for the control message budget (#590), against `030bf147`, in
an isolated debug app with the development Worker. Open, Page detail, Preview
paging, Query success, failure and cancel, a metadata-table Query, Generate
with independent readback, and generation cancel and Window close passed. The
over-budget paths are unit and in-process evidence only; Worker loss, remote,
multi-Window, theme and release-bundle cases were not run.

The [2026-10-04 plugin platform verification](research/plugin-platform-native-acceptance-20261004.md)
is the native pass for the plugin platform plan, against `99dad8ce` (code of
`70b37fe6`). It ran in an isolated debug app with the development Worker.
Passed:
- native picker Open, browsing to a Page detail read, and Preview paging;
- Query success, failure and cancel (including a cancel pressed right after
  Run), and a metadata-table Query;
- Generate, opening and querying its output, and generation cancel and
  Window close with nothing published;
- Worker confinement, Worker loss with Retry and Reopen;
- the Row Group colour against a pre-phase-6 screenshot.
Remote, multi-Window, theme and release-bundle cases were not run.

The [2026-10-03 authoring verification](research/plugin-authoring-verification-20261003.md#completed-native-follow-up-2026-10-03)
records fresh isolated debug Open, Schema and Preview paging against `728dbb01`
plus documentation-only verification notes. The 19-node Schema tree and Preview
windows `0–49` and `50–99` of 6,000 matched independent fixture expectations;
native quit reaped the Worker. Operation conformance remains separate in-process
evidence. This closes the helper smoke gate without extending remote or
distribution acceptance.

The [2026-10-03 operation diagnostics verification](research/plugin-operation-diagnostics-acceptance-20261003.md)
records bounded SQL error delivery through the native app, continued Query and
projection/Preview operation after domain failures, and separate protocol-fault
unit coverage. It does not extend remote or distribution acceptance.

The [2026-10-03 result ownership verification](research/plugin-result-ownership-acceptance-20261003.md)
records phase-2a checks against `d1c2a5b4` plus the working-tree changes. Native
Open/Preview/Query, delivered Runs after File close and Worker loss, detached
Editor return, consecutive generation and latest-output readback passed.
The in-process Host API baseline returned fetched raw bytes to zero after all
126 reading Jobs; this is owned-byte accounting, not a process-memory SLA.

The [2026-10-02 plugin reliability verification](research/plugin-reliability-acceptance-20261002.md)
records phase-1 automated gates and a fresh isolated native debug pass against
`495c8098` plus the working-tree repair. Open, Page detail replacement, real
Preview paging, Query success/failure/cancel, Worker loss/Retry/Reopen,
delivered Run preservation and Generate/reopen/query/cancel/Window-close
passed. PollJobs/cancel-ack timeout recovery is fault-injection unit evidence,
not native timeout injection; the report states the remaining limits.

The [inspection UI verification](research/inspection-ui-acceptance-20261001.md)
records the ten annotated presentation changes against `4abd6f69` plus their
working-tree diff. Native Open, Dictionary/Data Page detail, breadcrumb
return, Preview paging, Physical entries, byte selection, Query and the
nonactivating hover panel passed in an isolated debug app. The report separates
Browser Mock layout checks, native observations and untested cases.

The [2026-09-28 build and startup check](research/build-startup-acceptance-20260928.md)
records fresh default-Parquet release-bundle Open, Preview paging, Query,
Plans/Arrow and Generate/reopen/readback observations against `6e41c02c`
plus the dependency-synchronization repair. It lists the untested cases and
does not extend distribution or remote acceptance.

The [2026-09-29 File view redesign acceptance](research/file-view-redesign-native-acceptance-20260929.md)
records native Open, browsing, the File Tool, page reads, compound rows, the
file's layout, Preview, Introspect, Query and Generate, including a
cancellation and a Window closed during generation, against `357c58b5`.
Three presentation defects it found were fixed and re-checked at
`07665364`. A pre-existing defect it found, a canceled generation that
stayed `Canceling` (#532), was fixed and re-checked natively later that day
at `70e2dfc8`.

The dated reports under `docs/research/` (for example
[the SDK acceptance report](research/parquet-plugin-sdk-acceptance-20260926.md)
and the [P09 native report](research/parquet-plugin-p09-native-acceptance-20260926.md))
record real native passes, but each one binds to its own named build,
receipts and cases from before ADR-0155's 2026-09-26 removal of the
receipt/package system. They remain useful for regression selection and do
not extend automatically to a newly built artifact, and they do not cover the
single-Worker-binary/build-identity/generalized-`plugin.json` behavior that
replaced what they tested. Behavior they covered must be re-checked natively
after each phase of `docs/SIMPLIFICATION_PLAN.md` that changes bridge or
backend behavior. The pre-ADR-0155 per-format (Paimon, Iceberg, Delta, Hudi,
ORC, Avro) acceptance records in `docs/research/` are historical evidence for
removed code; they do not describe the current tree.

The [Tab/navigation implementation checks](research/navigation-implementation-acceptance-20260930.md)
record the new automated gates, Browser Mock observations and the final
scoped native pass on `9e914901`. Cross-window replay, SQL-focus shortcuts,
branch/close behavior, moved-page scroll and window return passed after two
native defects were repaired. Physical side-button delivery and the complete
repeated Preview/Introspect/Generate matrix remain outside this pass.

The [2026-09-30 dependency/toolchain upgrade checks](research/dependency-toolchain-upgrade-20260930.md#implementation-and-verification--2026-09-30)
record the DataFusion 55.1 / Arrow-Parquet 59.3 working-tree gates and a fresh
native debug smoke against `9388550f` plus the upgrade diff. Open, V2 Page
detail, paged Preview, Query/Plans/Arrow, Query failure/cancellation and
Generate/reopen/query passed. Generation cancellation and Window close during
writing left no published partial batch or staging directory. The report
identifies its isolated temporary app, compiler/linker notes and omissions;
it is not release-bundle or distribution acceptance.

## Not accepted

- Code signing, notarization, Gatekeeper acceptance, or any distribution
  channel for `Prisena.app`.
- A real S3-compatible remote integration lane (the digest-pinned Silo lane
  was removed on 2026-09-26) or a remote/release claim that depends on one.
- x86_64 native UI execution; the engine-free Host dependency gate
  (`bun run format-host:check`) passing on both macOS targets is dependency
  evidence, not x86_64 execution.
- The complete repeated native layout matrix (every size/theme/alignment/
  title-drag/fullscreen combination); representative cases only.
- Arbitrary-format extension beyond the disposable `csv-probe` proof recorded
  in `docs/SIMPLIFICATION_PLAN.md`, and native UI acceptance of the
  development CSV plugin (implemented in phase P5a; Browser Mock evidence
  only).
- A release latency/memory budget or a constant-footprint guarantee.

## Evidence and scope rules

Record **passed**, **failed**, **blocked**, **not run** or **not applicable**
per case. A blocked external test is not a source pass or a source failure.
Every fresh native record must identify the source revision plus relevant
dirty changes, build configuration, selected plugin identities, build
profile, OS/architecture, fixture identities and observed cases.

- Pure/frontend/Rust tests establish the exercised model or contract.
- Selected-bundle and dependency checks establish inclusion/exclusion, not a
  working native picker, Worker or WebView.
- Browser Mock is labelled, source-free presentation evidence. It cannot prove
  native authority, AppKit sheets, process failure/reaping or remote reads.
- Native functional observations establish only the tested workflow.
  Independent readback verifies generated values; producer reopen alone is
  not an oracle.

Use isolated, ownership-labelled test roots and synthetic credentials. Restore
changed appearance, reduced-motion and default-plugin preferences; preserve
user data and published outputs.

## Sign-off record

Lead accepted the combined scoped #596 evidence after checking the source/profile bindings and dedicated Console capture. The exercised resource transition, refusal/recovery, owning-Window and cleanup paths passed; no terminal/result loss was observed in the focused Console run. The 32 callback warnings remain unassigned, and the compatible baseline establishes the recorded CPU-cancel/sourceChanged symptom predates B2. Neither finding is described as fixed or universally harmless. This sign-off preserves the recorded omissions and does not extend native evidence to remote, distribution or resource-performance guarantees.

The [2026-10-05 resource-policy native status](research/plugin-followup-resource-policy-native-acceptance-20261005.md)
records one console check at 17:36:19 CST with both lock indicators Yes.
The original `705fc626` paired app was verified but never launched; its native
resource/inspection/Query/Generate/theme/Inspector cases were blocked or not run.
Later `11823e4d` only adds setting-range copy, and `4de117e3`/`03d983c0` only adjust the
measurement harness. Browser layout and confined Worker probes stay separate;
#595 is historical evidence and does not sign off B2. The later new review pair
was actually exercised on the unlocked desktop at 21:06–21:45 CST; use the
[scoped #596 native record](research/plugin-followup-resource-policy-native-acceptance-20261005.md#actual-native-acceptance), together with the [focused Console record](research/plugin-followup-resource-policy-native-acceptance-20261005.md#focused-console-acceptance) and its preserved warnings/omissions, for current sign-off.

The [2026-10-05 executor/scheduling native pass](research/plugin-followup-executor-scheduling-native-acceptance-20261005.md)
records real WKWebView execution at checkout `95f49b46` with the `fb7fd519` paired
app (only documentation differs): Open/Preview/Page, executor settings 1/2/4 and
Restore1, frozen Runs/Plans/Arrow, failure/cancel/recovery, two owning Windows
and four legal Sessions with rotation/FIFO, Generate/DuckDB/nation, SF1 cancel
and last-Window-close cleanup, light/dark at the actual 1080×700 minimum, and
dedicated Inspector. Its Errors filter was empty; Tauri missing-callback
warnings remain an observation with cause/regression unestablished. Detailed
Restore1 Plans/Arrow were not reopened; a follow-up was blocked by renewed
console lock at 14:03 and ran no interface case. Remote, release, CSV native and the
complete Window/layout matrix remain untested. Earlier 12:13/13:11 locked
attempts and Browser Mock evidence remain separate. Formal app metadata and
root debug/fixture hashes were unchanged; all task processes were stopped.
Lead accepted the scoped pass after bounded callback review: all 12 tested
Queries had observed terminals and all seven successful Queries delivered and
acknowledged results. An event-disposal race emits the same warning on the
baseline and implementation at a controlled IPC seam, but the native warning
IDs remain unattributed. The report preserves that limit and the optional
Restore1 repeat-page gap; no warning suppression or production fix was made.

The [2026-10-07 observability native record](research/observability-native-acceptance-20261007.md)
passes the Performance step (step 11 above) on isolated `tauri build --debug` bundles at `ae1ad524` and `847ea2e3`,
plus the development line under `bun run dev`. It covers the 60-second, Jobs-settled,
600-second and manual cutoffs, Watching snapshots, expiry, NSSavePanel cancel, save
and failure, 0600 sentinel-clean exports, owner and Editor routing, Generate, keyboard,
appearance, the minimum Window and the React profiling build. It found and fixed a WebKit
state-update defect (#606) and nullable export fields (#607). The WebView console was not
inspected.

The [N01 follow-up](research/ui-audit-native-acceptance-20261007.md#n01-后续根因与原生复核2026-10-07)
establishes a warm Editor callback/Owner IPC realm mismatch for application settings
and capability-directory events. The authenticated Owner bridge reduces the same
cold Open/settings flow from five native warnings to zero at `ed0ab174`; COUNT,
Editor settings synchronization and return/close also pass. This later result
supersedes the original N01 pending cause; it does not claim every Tauri race absent.

The initial [2026-10-07 UI audit native record](research/ui-audit-native-acceptance-20261007.md)
binds one isolated debug bundle to `5b76c9ab` on macOS 27.0.1/arm64. Query failure
guidance/Run names, the specified layout/resource interactions and real Plan
shortfall presentation passed; Worker loss affected only its own capture, with
subsequent real Owner/Editor finals complete. N01 remains: the first callback
warning belongs to the capability-directory event, but its original disposal
cause is pending. N02 is expected Host policy: Recording Stop/deadline conservatively
mark an unavailable Worker tail even without a participating Worker; Watching
snapshots do not. N03 initially failed the minimum-window Map layout when the Panel
and expanded warning were both retained. Its separately recorded `e0f3c1ed`
follow-up preserves the 220px Panel and a 240px Map/Raw/Profile surface, reachable
through keyboard scrolling; minimum Light/Dark and large-window native checks pass.
The report keeps both the original failed geometry and the later build binding.

Add each new result to a dated report under `docs/research/` with a short
line here when it changes the acceptance boundary. Preserve raw sanitized
receipts/measurements and disclose failures or blocked cases. A doc-only
cleanup does not update the historical tested source, signatures, counts or
pass dates. The complete pre-reconciliation per-ADR checklists and sign-offs
through 2026-09-26 are preserved in
[Local acceptance history](research/local-acceptance-history-20260926.md);
those recorded pass/pending states remain unchanged.

## Explicit observability baseline evidence

The phase5 ignored unit probes use the formal HostedPlugin spawn/Seatbelt/Session/Job
path and are separate from GUI acceptance. Warm Query asserts one Worker epoch and
Session; cold Open asserts each Worker is newly spawned and reaped. Off/Recording
and Off/Watching runs retain 24 samples per condition in balanced blocks; capture
blocks prove accepted placed begin/end records and bounded final-tail drain.
Cold per-Job observations park a healthy receiver after complete scopes, ingest
queued tail and retain the endpoint until freeze; subsequent shutdown is outside
that observation interval. Warm Query additionally proves reservation summaries.
The JS Off gate probe uses production modules under Bun and proves no performance
clock read or record; it is not a WebKit run. Fixed terminal timing, paired empty-loop
controls, timer-call floor and stderr I/O perturbation are recorded separately.

These probes do not close native Status Bar, Help menu, multi-window, Editor,
NSSavePanel/cancel/failure or normal/profiling GUI checks. The
[2026-10-07 native record](research/observability-native-acceptance-20261007.md)
closes them separately. Browser Mock and confined subprocess evidence must never be
relabeled as native GUI acceptance.

The [phase5 verification record](research/observability-phase5-verification-20261006.md)
binds the completed non-GUI experiments to clean source, actual compiler inputs
and binary/fixture hashes. After the Lead review fixed a Worker send-path loss,
every warm and cold Recording/Watching run has complete coverage and a qualified
A/B contrast. These comparisons do not become a GUI or release sign-off.


## P2a table-source native prerequisite (2026-10-22)

[The source-authority native record](research/table-source-native-acceptance-20261022.md)
binds the completed affected Parquet smoke to implementation `bf6ae6c4`, paired
executable hashes and actual Host startup identity. Source-change refusal,
unheld Bytes windows, cancellation/recovery, Worker Retry, Generate and Session
FD cleanup were observed through the native app. It does not establish table
plugin semantics, the full historical GUI matrix or minimum-window acceptance;
P2a changes no frontend/layout. [The migration ledger](TABLE_FORMAT_PLUGIN_PLAN.md)
retains the pending format and combined gates.

## Table prerequisites P2b–d: integrated verification (2026-10-22)

Pre-rebase implementation `8763232d` in draft
[#696](https://github.com/prisena/prisena/pull/696) adds generic source-v10
directory-marker recognition,
optional file facts, explicit root/metadata selection and guarded native source
acquisition. No current declaration exposes a directory target; this is not
Delta/Iceberg native acceptance.

The five guarded source/cancel commands require a currently registered native
Window and an existing Workbench. Presence and owner lookup share the Host
registry mutex; a stale queued invocation cannot lazily create a replacement
owner. Unit regressions cover retirement/release/recreation, source shape,
metadata containment/root replacement, pre-registration and in-flight cancel,
failed preparation, bounded state and overflow refusal. Client tests cover
accepted/lost/malformed replies and preserve prepared Job cancellation.

The following automated results describe pre-rebase implementation `8763232d`
from P1 main. They are historical evidence, not verification of the combined
P2a/P2b–d tree.

Automated verification passed: 402 tests across model/contract/Host/core/schema
crates (four ignored), 127 Tauri library tests (four ignored), warnings-denied
all-target Clippy for those packages, 2,385 Bun tests, frontend build and all
11 bundle selections. All 98 schemas and both generated TypeScript wire
outputs were current; plugin, mark, import and engine-free Host gates passed.
The Retry regression fixture now contains its actual file discovery Entry;
production directory Opens keep their required fresh-selection behavior.

P2a subsequently completed its affected native smoke and merged as `a0a57593`
in [#695](https://github.com/prisena/prisena/pull/695), as recorded above.
[The combined P2b–d record](research/table-directory-native-acceptance-20261022.md)
binds the integrated Rust/native source to `b4df8408`, with frontend checks at
`848edb02` before its Rust-only consumer fix. The combined workspace run passes
1,132 tests (24 ignored), workspace Clippy/format and all 98 wire schemas; the
complete Worker gate, fresh build, six spawned-Worker tests and 37-check
confined proof pass. The browser presentation checks use actual 400×270
System/Light/Dark viewports. Native Parquet chooser/source entry, known-file
summary, Query/cancel/recovery, source mutation/Open Latest and published-output
Open, Worker loss/Retry/Reopen and final FD/quit cleanup have passed. The
record states the narrower scope, including untested fresh Preview/Bytes
mutation, Generate cancel and native minimum size. Draft
[#696](https://github.com/prisena/prisena/pull/696) awaits
exact-head merge after completed independent source, integration and evidence
reviews. P3/P5 must subsequently prove
the real table-specific native chooser, recognition and Document workflows;
neither helper tests nor Browser Mock presentation closes those gates.


## Shared JSON admission: affected Avro native regression (2026-10-22)

[The scoped JSON record](research/json-admission-native-acceptance-20261022.md)
binds implementation `a84630bb` to a fresh `avro-development` paired app and
executable hashes. Explicit Avro Open/read/Query preserved the demo's 3/6/−6
aggregates; the equivalent escaped duplicate schema key failed before Session
publication, and the next valid Open succeeded without manual Retry. Parquet
Open/count remained 6,000. Both live Workers released their fixture descriptors
before native Quit ended Host and Workers. The record excludes the earlier
wrong-entry routing failure from parser evidence. Workspace 1,148/24 ignored,
checked Avro inventory/harness, four affected Worker modes and frontend gates
passed. It does not claim the full Worker combination gate or a new historical,
appearance, loss/cancel/source-change matrix; real table plugins remain later.


## Delta checkpoint metadata integration (2026-10-22)

[The scoped checkpoint record](research/delta-checkpoint-native-acceptance-20261022.md)
binds b753ff93 and paired executable hashes to native V2 JSON-root/checked
Parquet-sidecar Open, base/tail state and captured Bytes, exact large Version
routes, typed nullable values, immutable old Tabs/Open Latest and member
refusal/recovery. JSON-only Open, Parquet Preview/count 6000/Plan/Profile,
retained Run ownership, source-descriptor release on both live Workers and
observed Quit pass. Complete locked checks pass 1384 Rust tests/24 ignored,
2395 Bun tests, 22 Worker/13 frontend selections and generated/dependency gates.
Separate recorded Browser Mock views cover System/Light/Dark/400×270.
The record distinguishes the V2 Parquet confined-Worker case and the unconfigured
opt-in pressure probe from GUI acceptance. Delta Preview/SQL, Iceberg and the
remaining migration matrix are not accepted by this record.


## Owned checked-data handoff: affected native callers (2026-10-23)

[The scoped native record](research/delta-owned-handoff-native-acceptance-20261023.md)
binds clean 871394b9 and paired hashes to four-plugin native regression: ORC
Preview/count/id sum 4/10; Avro 15-field Sample rows/count/id/nested sums 3/6/−6;
Parquet Preview 0–49/count 6000 and real Results/Plan/Profile. Delta metadata
opens Version 9 and its actual checked sidecar/Bytes. File Tabs close while
completed Runs remain readable. After all Runs close, the same live Host/four
Workers have zero fixture FDs; native Quit then leaves all five PIDs absent.
Wrong-entry routing and lock-screen interruptions are excluded from parser
acceptance. No new cancellation/loss/source-change/appearance matrix, native
Delta rows, production admission or Iceberg support is accepted by this record.


## Shared OCF reader: affected Avro native regression (2026-10-23)

[The scoped native record](research/shared-ocf-native-acceptance-20261023.md)
binds clean b26b9dab and paired executable hashes to the moved reader. Avro
opens 1025 declared rows/205 Deflate Blocks; Sample rows reads 0–49 with all
15 fields. Full SQL returns count/id/nested sums 1025/525825/−525825 with actual
Plan/Profile. Parquet Preview/count remains 6000. Completed Runs remain readable
after File Tab closure; the same live Host/two Workers release all source FDs
after Run closure, before native Quit leaves all three PIDs absent. No new
appearance/cancel/loss/source-change/SQL-refusal matrix or CompleteOcf/Iceberg/
Delta-row authority is accepted. The integration record distinguishes setup
failures, overlapping automated totals and later required stages.


## Checked-reader storage factoring (2026-10-23)

[The scoped record](research/checked-reader-storage-refactor-acceptance-20261023.md)
binds clean 07c05996 and paired hashes to Delta V9/checkpoint8, actual checked
sidecar2rows/12chunks/22pages, PAR1 Bytes and the further window at 16384.
Parquet Preview/count6000/Plan/Profile remains. File Tabs close while the
Parquet Run stays readable; the same live Host/two Workers release all source
FDs after Run closure, before native Quit leaves all three PIDs absent. Rust
workspace1404/24ignored, helper89/28 and actual Delta provider48/31/strict gates
pass. This private factoring adds no range acquisition, production funding,
native Delta rows or new appearance/cancel/loss/source-change matrix.


## Explicit checked column ranges: existing native callers (2026-10-23)

[The scoped record](research/checked-column-ranges-proof-20261023.md) binds clean
c0857a62 and exact paired hashes to Delta V9/checkpoint8, sidecar2rows12chunks22pages,
PAR1/further Bytes and Parquet Preview/count6000/actual Plan/Profile. Completed
Run evidence remains readable after File Tabs close. The same live Host26911/
Delta27097/Parquet27200 release all source FDs after Run closure, before observed
Quit leaves all three absent. Helper109/28, root workspace1424/24ignored and
actual excluded Delta60/31/strict/source/cohort gates pass, with the test-only
mapping/evolution increment distinguished. This accepts no native range-backed
rows, production funding, metadata/DV/source authority or new appearance/cancel/
loss/source-change matrix. Delta Preview/SQL, Iceberg and P7/P8 remain required.

## Prepared descriptors and reaped Worker scratch (2026-10-26)

[The scoped native record](research/prepared-descriptor-native-acceptance-20261026.md)
separates the broad Parquet common regression on `1df845fb`, its failed ordinary
Quit, the incomplete `75fccb40` fix and final clean production `7c451f22`.
The final signed debug-Host/release-Worker pair passes fresh Open-only Cmd+Q
and native Quit while a genuine heavy Query is Running: each original Host
disappears, its Worker is reaped and its exact scratch directory is removed.
Manual GUI/AX observations and OS process/result JSON have separate scopes.

The earlier run covers Preview/data and metadata COUNT/Plan/Profile, actual
Query cancel/recovery, source mutation/Open Latest/rename-over, Generate/reopen,
retained Run and zero source FDs, plus Worker loss/Retry. Those broader cases
are not relabelled as rerun on the final pair. Final workspace gates pass
1,622 tests/27 ignored and strict Clippy on the final production source plus
two explicitly test-only changes. This qualifies common lifecycle regression,
not DuckDB support, new full appearance/minimum-window coverage or genuine
Generator cancellation; Host-crash orphan recovery remains unimplemented.

## Declared standalone file leases: existing native caller (2026-10-26)

[The scoped verification record](research/standalone-file-lease-native-verification-20261026.md)
binds clean `5585c5ea` and exact paired hashes to Parquet Open/Preview 0–49,
data COUNT 6,000, retained metadata COUNT 12 and actual Plan/Profile. Run 1
stays readable after File Tab closure. The same live Host/Worker release the
fixture FD after all Tabs close; ordinary Cmd+Q then removes both processes
and the exact scratch directory. Current workspace 1,776/28 ignored and strict
checks pass; the earlier 30-selection Worker matrix retains its own cohort.
Seven fresh real spawned-Worker gates also pass against the signed Worker
and repaired Host library. All seven
production lease policies remain None. This verifies the generic mechanism and
existing caller regression, without DuckDB rows, native resource-profile/C++
adoption or a new appearance/cancel/Generate/loss/Retry matrix.


## Neutral Session Query catalogs: current native caller (2026-10-27)

[The scoped verification record](research/session-query-catalog-verification-20261026.md)
binds clean `08fc484f` to the fresh signed macOS 27 ARM debug-Host/release-Worker
pair. Host SHA-256 is
`d1dc676b6690d36ebb3723ab9ee9b6f69d41b584dddd70e794085b6a011296a5`;
Worker SHA-256 is
`aff38624496fbcf57270bfcac6e26a9c9f6ee50875fabcfbae7c209f6483e18b`.
The selected Worker is bit-identical to its older build; new native observations
still qualify this integrated source separately.

Actual Open/Preview shows 6,000 rows/12 Row Groups and 0–49. Native SQL observes
data COUNT 6,000 (26 ms, four phases/255 metric observations), row_groups COUNT
12 (17 ms/seven observations), four public information-schema bindings
(9 ms/297 observations) and CROSS JOIN COUNT 72,000 (21 ms/270 observations)
with exact tablesRead `data,row_groups`. Run 1 remains readable after File
closure; all four Runs closing releases the same live Host/Worker's source
FDs from one to zero. Native Cmd+Q leaves Host 51486 and Worker 59219 absent and
removes the exact scratch (dev 16777232, ino 538189474), with no terminal kill.
The earlier stale accessibility-helper failure occurred before SQL dispatch
and is excluded from SQL evidence.

At clean `08fc484f`, workspace 1,861/28 ignored, strict checks, the full
34-selection Worker matrix (2,303/319 ignored), frontend 2,417/37,709 assertions,
18 selections and generated/graph checks pass. The unchanged presentation has
a separate actual 400×270/1280×720 System/Light/Dark 12-case browser record. ADR-0219 accepts only
the neutral component. This run adds no native SchemaQualified DuckDB reader,
source/allocation profile or DuckDB rows. Cancel/loss/Retry coverage remains
separate; later DuckDB stages remain required.

The same `08fc484f` pair also passes a real 400×270-point native window run
(800×540 pixels at 2×): System/Light/Dark Parquet binding help stays bounded,
keyboard focus is visible and Escape returns to the button. Native minimum-size
CROSS JOIN COUNT is 72,000 with four phases/270 observations. File closure
retains the result and source FD 1; final Run closure leaves the same live Host
23767/Worker 25337 at FD 0. Native Cmd+Q removes both and the exact scratch
(dev 16777232, ino 538281283), observed through its actual Host directory FD.
The 28-file evidence manifest is
`.scratch/p3-native-20261026/current08fc/native-min/files.json`. This qualifies
legacy Parquet presentation only, not a dynamic native DuckDB catalog.

Later integration of fixed main `4ba666f0` preserves HDFS documentation/excluded
proofs and Hudi active metadata. The recorded audit finds 5,454 shared
shipping/build/wire/dependency entries unchanged from `08fc484f`; their full
suite and native evidence remain bound to that source. The new Hudi test
Overview needs only `query_catalog: None`. At clean `2cd76563`, affected Hudi
unit tests pass 25, selected Worker Hudi tests pass 11 with one explicitly
ignored spawned-Worker gate, and both all-target strict checks pass. Affected
frontend/build/generated checks pass separately. The
[verification record](research/session-query-catalog-verification-20261026.md#later-main-coexistence-and-affected-hudi-checks)
preserves the initial compile nonpass, exact commands and audit scopes; this
integration is not labelled as a new full matrix or paired native run.


## Shared retained Query values: preserved7393 acceptance

The [source-bound application/native record](research/query-retained-value-native-verification-20261027.md)
records source `7393e45b`: workspace1,891/0, strict/schema checks, closed11, the
96-command Worker checklist and its matched Hudi+Parquet debug App. Ten real
Parquet Runs, Hudi active metadata, appearances/minimum window and normal Quit
are accepted only for that existing-None source/artifact cohort. Main #738
incorporates the shared runtime fixes; this historical evidence does not qualify
its new Some bindings or Hudi physical W/COW/MOR rows.

## DuckDB metadata native workflow (2026-10-27)

This is the historical P4 workflow and result at `b99d1001`. The later P5
Preview/Query candidate has scoped automated results and separate native gates in the
[source record](research/duckdb-row-source-candidate-20261027.md).

Use the explicit DuckDB Start action with a disposable closed fixture and the
`duckdb-development.json` selection. Check schemas, tables/view, complete quoted
names, columns and grouped constraints through the generic Document; rows,
Preview and Query must remain absent. Exercise each exact WAL sibling and a
real existing writer, corrupt-source refusal and recovery; rename/replace an
open input, retain its old metadata and use Open Latest for a fresh Session.
Close old/new Files separately and observe the actual FD/OFD owners. Verify a
real 400×270 window in System/Light/Dark, then Worker-loss/reap, Retry without
automatic Open, explicit Reopen, last-File release and ordinary native Quit.

The [completed scoped record](research/duckdb-metadata-native-verification-20261027.md)
binds clean `b99d1001`, the exact signed pair and MAC26 artifact minimum to
actual macOS 27.0.1 ARM observations. It sees two schemas/three base tables/one
unbound view, PK/UNIQUE/grouped FK metadata, five explicit refusals and same-pair
recovery. Rename/Open Latest retains distinct original/replacement FDs and
independent writer exclusion. All metadata source FDs release after the last
File, without restarting the Worker. Only `*-min-accepted` images qualify the
minimum-window evidence; earlier resize attempts and the incorrect Parquet
route remain excluded.

The same bundle separately passes native Parquet COUNT 6,000 (49 ms, four plan
phases/255 observations), five-row `region` generation/reopen COUNT 5 (27 ms),
and retained-Run source-FD release. Deliberate loss of owned DuckDB Worker 47171
removes its old scratch before Retry; new epoch-3 Worker 74299 opens no source
until explicit Reopen. Native Cmd+Q then leaves Host 44872 and all observed
Workers absent; all three exact scratch inodes (538805640, 538904610, 538928255;
device 16777232) are gone. Fixture hashes are unchanged. The Host's separate
Generator destination DIR grant remains until Quit and is not counted as a
source FD. P4 metadata verification does not accept ADR-0218's whole resource
boundary or P5 DuckDB rows/Query; its automated cohorts remain separately bound.


## DuckDB rows: scoped automated checkpoint (2026-10-27)

Clean `fe0bce50` passes the selected natural five-package batch: 304 component
tests/four ignored, ten actual in-process DuckDB Hosted Jobs and seven unique
neutral lifecycle tests (321 total), plus all-target strict. The
[source record](research/duckdb-row-source-candidate-20261027.md#scoped-automated-completion-at-fe0bce50)
binds exact features, artifacts, terminal logs and process-group retirement.
These are automated/in-process results, not a new native application acceptance.

The P4 `b99d1001` signed metadata workflow remains historical. P6 still needs a
matching confined Host/Worker row workflow, actual File/Run and source ownership,
cancellation/source-change/recovery, minimum-window/all appearances, Worker loss/
Retry/ordinary Quit and FD/OFD/scratch cleanup. Remaining matrices, platform,
release and recordings retain their own gates. ADR-0218 stays Proposed; native
C++ heap/RSS/read-volume bounds are unqualified.


## DuckDB local read-only development rows

[The source-bound record](research/duckdb-local-readonly-development-verification-20261027.md) owns the actual `5f7b5c47` signed ARM
Open/catalog, selected-table Preview, shared Query/Plan/Profile, source
refusal/revision/lifetime/loss/retry, Parquet regression and actual
400×270 System/Light/Dark/normal-Quit observations. The final acceptance source
is `cf2f1997b94702d893e80ba73150305c37620d65`; current integrated automation remains labelled `cf2f1997`.
Different App/source identities are not relabelled. ADR-0218 accepts only the
local native C++ funding exception, preserving managed/source/Job rules; Intel
runtime, native macOS 26 execution, whole-native memory and release/product
promotion remain separate. Recording/consumer publication adds presentation
proof only. Earlier excluded attempts remain excluded in the record.


WP7 review-repair presentation attempt: the browser access host was unavailable
for both Chrome and the isolated in-app browser. Native Chrome reached the
Browser Mock page, but subsequent external Window changes and cgWindowNotFound
prevented a reliable visual pass. Do not count this attempt as a new Light/Dark
or minimum-window acceptance. The candidate-directory keyboard menu and
confirmation-failure Retry flows have DOM/real-Tauri-JS-Channel unit coverage;
repeat visual/native checks in the owner's environment.


<a id="storage-browser-wp14--remote-layout-hints--owner-smoke-pending"></a>

## Storage Browser WP14 — remote layout hints — owner smoke

Status: the original finite WP14-4 owner checklist is complete in the
[source-bound native record](research/storage-browser-layout-owner-native-acceptance-20261103.md)
and its [artifact/numeric inventory](research/storage-browser-layout-owner-native-acceptance-20261103.json).
New functional observations use clean `de9e3fb4`; actual d78 System/Light/Dark
and 400 × 270 minimum-window observations remain bound to their original pair
as unchanged UI-module evidence, not a fresh de9 appearance run. The former
“owner smoke pending” link is retained as a historical entry point.

The source-bound **debug** OpenSSH/Pure-FTPd/ProFTPD protocol and request-count
checks retain their own [verification record](research/storage-browser-layout-protocol-verification-20261103.md).
Separate [release loopback timings](research/storage-browser-layout-performance-20261103.md)
retain all 60 pairs and their measured limits; neither record substitutes for
native owner observations. The run-sheet below remains a repeatable broader
workflow. Its additional trust/lifetime/source checks retain their own scope;
they do not expand the original WP14-4 owner closeout or establish full Reader,
100k/default-switch, general performance or remote table Open qualification.

Use the all-formats development selection so admitted Delta, Iceberg, Paimon
and Hudi declarations are present. The default Parquet-only product is not
expected to emit table layout hints. Work only with the isolated test vault and
explicit S3/SFTP/FTPS Connections. The owner enters credentials and accepts
verified host keys/certificates in native sheets; do not copy secrets into chat,
WebView fields or verification files.

1. On each source, mount the fixture parent. Expand `t`, whose own listing
   contains `_delta_log`, `metadata`, `schema` and `.hoodie` directories (S3
   returns corresponding Prefix names with `/`). Confirm all matching format
   names are available in the layout description and that remote table reading
   is unavailable. A layout hint is not a recognized table or source grant.
2. Collapse `t`: its hint disappears with its observation lease. Re-expand and
   wait for actual listed rows before it returns. Mount `t` itself as a Root
   and check the Root's own hint. The parent must not inherit a child's hint.
3. Expand `s`, `u` and `f`: their `_delta_log` symlink, `_DELTA_LOG` spelling and
   `_delta_log` ordinary file respectively produce no directory layout hint.
   Do not interpret absence of a hint as proof that the directory is not a table.
4. Confirm double-click and Enter on the hinted directory only expand/collapse
   it. Its context menu and hint details offer no table Open. A Parquet file in
   that directory keeps its existing file action (S3 Open or SFTP/FTPS Open
   Copy); this never applies a table log. Confirm Local directory recognition
   and Local Open still work, and HDFS/legacy Roots gain no layout hint.
5. Use the long fixture to observe a marker, then scroll until its row is
   evicted: the positive hint remains. After an authorized, complete refresh
   actually reports its removal, the hint withdraws. Partial listings, filters
   and ordinary pauses do not invent a negative table statement. Rebind/revoke
   and trust-change retirement remove the old lease's fact.
6. Check system/light/dark and the minimum native window. Hint details must
   remain legible, keyboard focus visible, and Tab/Shift-Tab reachable without
   a closed popover retaining focus. Confirm the complete ambiguity description
   and no extra spinner, Open action or geometry change.

Record screenshots, raw request-count reports and paired timing results under
WP14-4's verification record. OpenSSH/Pure-FTPd/ProFTPD are positive protocol
cohorts; vsftpd has no MLSD and is only a NotQualified/no-listing/no-hint case.
Run the protocol scripts only during the coordinator's exclusive fixture slot:
the FTP cohort uses fixed ports and must not replace a live acceptance cohort.
The command recipe and pending gates are in
[WP14-4 preparation](research/storage-browser-layout-acceptance-preparation-20261102.md).
