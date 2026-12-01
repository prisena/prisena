# User guide

This guide describes how to use the current development application. It
follows the default Parquet workflow. The development formats use the same
Outline, pages and Tools where their plugins declare them; the
[format table](../README.md#formats-and-storage) links each plugin's guide.
The [Product Map](PRODUCT_MAP.md) owns the full capability list and its
limits.

## Open a file

Choose **Open File…** and select a Parquet file. You can also add a local
Workspace folder and open Parquet files from Explorer.

With the default macOS bundle, use Finder's **Open With →
Prisena** for `.parquet` or `.pq` files. To make double-clicking open them
in Prisena, select one such file in Finder, press **⌘I**, choose **Prisena**
under **Open with**, and click **Change All**. Repeat the steps for the other
extension if Finder treats it as a separate type.

The tracked [`test-data/prisena-demo.parquet`](../test-data/prisena-demo.parquet)
is a ready-to-use example. It contains 6,000 rows in 12 Row Groups, 15
physical leaf columns, nested Struct/List values, Decimal and UTC Timestamp
fields, ZSTD compression, dictionary encoding, and
statistics/index/Bloom-filter evidence. Create a disposable copy without
changing the tracked fixture:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

Opened data stays read-only. File structure is captured at Open. Preview and
a Page's detail perform bounded reads: Preview while its Tool shows a local
page, and a Page's detail when a local Page opens.

## Move through the structure

Use Outline, the structural Breadcrumb and the links on each page to move
through Schema, Row Groups, Column Chunks and Pages. Each level shows its
compression, encodings, statistics, indexes and Bloom-filter evidence where
available.

The Structure overview (the Quick Look) draws the file's bytes to scale,
region by region as its footer declares them, and visualizes structure and
load distribution. Drill into a Row Group or column and preview a bounded
window of its data. The **Preview** Tool shows each page's rows as you open
it.

## Inspect a Page

Opening a Page of a local file reads its Page detail onto its page: bounded
decoded-position evidence and a preview of its bytes. Its decoded entries are
in the **Physical entries** Tool. On a dictionary-encoded Page each entry also
shows the dictionary index its value was looked up by. A remote file's Page
reads its detail when you ask.

Open the bytes whole on the Page's Bytes page. It shows them on disk, header
first, at Page and file offsets, and for a compressed Page its decompressed
payload. Read them in hexadecimal or binary with ASCII, each part in its own
colour, window by window as you browse or go to an offset.

Click a byte, drag across several, or Shift- or ⌘-click another to select
every byte between. The **Selected bytes** Tool reads the selection as the
numbers exactly its length holds (one byte is never an int64), with the
header field that holds it and what its parts decode to.

## Query with SQL

Apache DataFusion executes read-only queries against the open file as `data`.
Open **Query** and run, for example:

```sql
SELECT COUNT(*) AS row_count FROM data;
```

```sql
SELECT * FROM data LIMIT 100;
```

Each accepted query gets its own numbered Run Tab. A succeeded Run shows:

- **Results** in the bottom Panel: its rows, or its Arrow batch summaries;
- **Plan** on its page: one plan phase, as a map or the engine's text, with
  the selected Plan operator in the right Side Bar;
- **Profile** on its page: the runtime metrics it kept while Collect metrics
  is on, as its operators by share of time with each one's engine summaries
  and partitions, and every observation in one searchable table;
- what it read and the bounds it kept to, in Properties.

A failed or canceled Run keeps its page, with the plans and partial metrics
it left, when it left any.

Open Results from the Run page to show its rows or batch summaries in the
bottom Panel; its active state follows the Panel, while Plan or Profile stays
on the page. The next Run opens on the address you chose last. A later query
creates a new Run without replacing an older open Run. If you navigate away
while it runs, completion leaves your newer browsing position in place.

Query results retain a bounded window while reporting totals from the
completed execution. By default a Run retains up to 500 rows and 64 Arrow
batch summaries; **Retained result rows** and **Retained batch summaries** in
Settings change those bounds
([Application settings](APPLICATION_SETTINGS.md)). The retained window is an
evidence view, not a complete result export or a whole-application memory
cap. Rows reach the interface as bounded Arrow IPC frames rendered by one
shared virtualized grid.

## Generate test data

Choose **Data generator**, select TPC-H tables and Parquet settings, then
choose a local output folder. Generation creates new TPC-H-derived Parquet
datasets with configurable Row Groups, Pages, compression, dictionary
encoding and indexes. It never overwrites an existing output directory. Open
the published files directly from the completed generation. The
[Data Generator](DATA_GENERATOR.md) guide owns the writer controls and output
semantics.

## Arrange your work

Open multiple files, arrange Tabs in split Panes or Editor Windows, and keep
each file's revision and query results independent.

Back/Forward follows Tab and page visits across one Workspace's windows and
restores the latest page scroll position. Use the titlebar arrows,
Control+- / Control+Shift+- or mouse side buttons. History is limited to 50
positions and never reopens a closed source or reruns a Query.

Open Tabs, Sessions, Roots and Run history are held in memory and are not
restored after quitting. The Tool layout and its sizes, the main window's
frame and view choices such as the Quick Look's colouring are remembered.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| ⌘↩ | Run the query |
| ⌘. | Cancel the running query |
| ⌘1, ⌘2, ⌘3 | Show a Run's Results, Plan and Profile |
| Control+- | Back |
| Control+Shift+- | Forward |

The **Query** menu offers the same query commands.

## High-refresh displays

Enable **Settings → Appearance → Prefer high refresh rate** in development or
release builds, then restart Prisena. The saved choice applies to all windows
in that launch. It requests faster WebKit updates where supported; the
default keeps the system policy. See
[compatibility and measurement limits](BUILD.md#native-high-refresh).

## Local performance evidence

The Performance control offers 60-second recording, optional Job-settlement
extension and Watching snapshots of the last 30 seconds. Preview timing
statistics, copy a summary or save one local JSON; capture is off by default
and uploads nothing. Worker streams include real scopes, observed queue
reasons, Query/Worker reservation peaks and exact executed-plan spill;
missing ends remain partial. Native GUI/export acceptance remains pending;
see [Local Acceptance](LOCAL_ACCEPTANCE.md).

## Remote storage in development builds

The Explorer uses the bounded Storage Browser for directories selected
through the macOS filesystem picker. The opt-in `loopback-development.json`
selection adds Connections to remote storage for single Parquet files. Start
it with
`PRISENA_BUILD_CONFIG=build-configs/loopback-development.json bun run dev`.

**HDFS.** The selection supports SIMPLE and Kerberos HDFS with ordered
NameNodes, including stock protected DataNode transfer. Add a Connection and
mounted path, check and browse the directory, then use **Open** or **Open
As** on an ordinary replicated Parquet file. It supports Preview, Page
detail, Page bytes and single-file read-only SQL. The automated fixture uses
stock Hadoop 3.5.0. Paired native acceptance is tracked in the run-sheet.
[HDFS Connections](HDFS_CONNECTIONS.md) ·
[Native run-sheets](LOCAL_ACCEPTANCE.md#stock-kerberos-hdfs-native-file-acceptance)

**S3.** Connections saves AWS Regional or custom S3-compatible settings and
named bucket prefixes for Explorer browsing. An explicit **Open** on a
Parquet object supports bounded Preview, Page reads and read-only SQL through
Host range reads.
[S3 browsing](STORAGE_BROWSER.md#s3-on-the-remote-development-selection)

**SFTP.** The selection supports SFTP mounted directory browsing. Save
credentials in the native Vault and use Check Path to see the presented host
key. Verify its fingerprint before browsing in Explorer. Use **Open Copy** on
a Parquet file to capture up to 512 MiB for inspection, Preview and SQL.
[SFTP browsing and Open Copy](STORAGE_BROWSER.md#sftp-on-the-remote-development-selection)

**FTPS.** The selection supports explicit and implicit FTPS Connections,
mounted path checks and read-only Explorer browsing. Confirm the server
certificate and activate a saved path to browse its directories. Use **Open
Copy** to inspect or query a temporary Parquet copy of up to 512 MiB.
[FTPS Connections and Open Copy](FTPS_CONNECTIONS.md#opening-files)

Remote table formats are not implemented. HDFS file reads refuse
erasure-coded files, encryption-zone files, symlinks and files under
construction; ViewFS, WebHDFS and writes are outside the HDFS scope.
[Remote reading scope](HDFS_REMOTE_READING.md#reading-scope)
