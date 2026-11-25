# 远端表格式：设计提案

- 日期：2026-11-25
- 状态：提案。没有实现，没有决定；第 8 节的事项需要所有者确认。
- 工单：[#1097](https://github.com/prisena/prisena/issues/1097)，属于执行计划
  [#1078](https://github.com/prisena/prisena/issues/1078)
- 依据：[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)、
  [ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)、
  [ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)、
  [ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)、
  [重启计划](remote-storage-restart-plan-20261119.md)
- 代码基线：`main` 的 `44bc6c9fc`

## 1. 结论

1. **只做 HDFS 和 S3。** 这两种协议有范围读。SFTP 和 FTPS 只有单文件捕获副本，
   ADR-0242 明确不做目录和多对象副本，这一点不变。
2. **一个读取 Job 一条表范围通道。** 它绑定一个表根。Worker 在根内只能做三件事：
   列一个目录、观察一个成员、按成员读一段字节。路径规则、预算和见证都由 Host
   执行，Worker 仍然没有凭据，也没有网络。
3. **Session 钉在 Open 选定的版本上。** 表格式的写入协议不修改已经写出的文件，
   所以版本用到的成员按“写后不变”对待：每次读都以 Open 时观察到的成员见证为条件。
   目录不在每个 Job 重新列出，新的提交不会让已打开的 Session 失效，**Open Latest**
   重新解析。这和本地不同：本地每次操作都重新列出 Required 目录，要求完全相等。
4. **第一个格式是 Delta。** 它只列一个目录，路径都是相对路径，版本取自列表。
   然后是 Paimon、Iceberg，Hudi 最后。
5. **需要一条新的决策记录。** 它部分取代 ADR-0244 第 1 项（远端表不能 Open）和
   ADR-0188、0213、0214 的“只读本地”范围，并给 ADR-0299 的操作上限加三个维度。

## 2. 现状

### 表插件

- Delta、Iceberg、Paimon、Hudi 只声明 `localDirectory` 来源。四个插件的 Open 都先
  检查 `!is_remote()` 和本地表根形式，远端来源直接拒绝（例如
  `plugins/formats/delta/native/src/lib.rs` 的 Open 入口）。
- SDK 的 `SourceAccess`（`crates/prisena-plugin-sdk/src/local_table.rs`）只有一个
  实现 `NativeAccess`。它的三个动作是 `check`、`list`（一层目录）和 `open`
  （返回持有的文件描述符）。成员以描述符持有，读取用 `pread`。
- 成员见证是本地 `fstat`：设备号、inode、长度、mtime 和 ctime。每读 64 KiB 前后
  都重新检查一次。Open 之后的每次操作（Preview、Query）在开始和收尾时各重新验证
  一次全部 Required 成员和 Required 目录；Required 目录要重新列出，名字、类型和
  每项见证都必须相等。
  Discovery 目录在 Open 之后不再重列。
- 默认上限（`TableInputLimits`）：64 次列表、65,536 个目录项、512 个成员、每次读
  1 MiB、元数据合计 8 MiB；格式只能收窄。路径必须是相对路径，最多 32 段，不能有
  `.` 和 `..`。

### 访问层与范围通道

- 访问层的后端有 `list`、`stat`、`read_range` 三种读取能力
  （`crates/prisena-storage-access/src/contract.rs`）。HDFS 和 S3 支持范围读；
  SFTP 和 FTPS 的 `read_range` 返回不支持。
- **一个操作只读一个文件。** HDFS 后端在一次操作里只保留一个读取文件，换路径就
  拒绝；S3 后端只保留一个带见证的对象，读取带 `If-Match` 和 versionId。
- 列目录的上限：HDFS 每个操作最多检查 10,000 项、显示 5,000 项；S3 每页最多 1,000
  个 key。目录项自带身份：HDFS 有文件 ID、长度和毫秒 mtime，S3 有自己的对象事实。
- 见证：HDFS 是文件 ID、长度、mtime 和有序的块标识（池、块 ID、generation stamp、
  偏移、长度）；S3 是 bucket、region、key、ETag、可选的 versionId、长度和 mtime。
- 范围帧 v2（`crates/prisena-format-plugin-contract/src/range_channel.rs`）只有偏移
  和长度，没有成员标识；一个 Job 最多 8 个未答复的读。一条通道绑定一个文件和它的
  见证，Open 时记录，后续 Job 要求相同，成功收尾时 Host 再观察一次。
- Worker 端的 `RemoteReadBudgetPolicy` 已有 `unique_objects`（2,048）、`list_pages`
  （64）、`list_items`（32,768）三个字段，但运行时没有执行它们；Host 的操作上限
  也没有这三个维度。
- 现有文档里“以后再做”的说法：`docs/PLUGIN_NATIVE_LIFECYCLE.md`（“A remote
  directory scope is deferred”）、ADR-0298（“A remote directory kind for table
  formats comes later”）、`docs/PRODUCT_MAP.md` 与 ADR-0244（远端表 Open 不采用）。

## 3. 表范围通道

### 3.1 来源与作用域

- 新的来源类型 `remoteDirectory`，用于目录目标，派生新的权限
  `RemoteDirectoryRead`。它需要新的声明版本（`prisena-format-plugin-source-v14`），
  并且和 `remoteRange` 一样只在设置了 `remoteSources` 的构建选择里出现。
- 作用域由 Core 计算：Connection Revision、Mount 和表根。HDFS 是一个绝对路径，
  S3 是 bucket 加前缀。用户在 Explorer 里选的是目录行，Core 在该 Root 的 Access
  Lease 下绑定它，和现在绑定文件行的方式相同。
- Iceberg 还需要一个元数据文件。它沿用本地的 `tableWithMetadata` 形式：表根加根内
  的一个相对路径，Open 时由 Worker 观察。

### 3.2 帧

范围帧 v3 在 v2 的 48 字节帧头之外加三种请求，回复按请求 ID 对应，仍然最多 8 个
未答复：

| 请求 | 内容 | 回复 |
| --- | --- | --- |
| List | 根内的相对目录、可选的 `start_after` 名字、续传令牌 | 一批目录项：名字、类型、长度、mtime；最多 1,000 项、1 MiB；续传令牌 |
| Observe | 根内的相对文件路径 | 成员编号、长度、mtime 和不透明的修订串 |
| Read | 成员编号、偏移、长度（最多 8 MiB） | 数据，或者失败码和上限维度 |

- `start_after` 让 Delta 从 `_last_checkpoint` 指向的版本开始列 `_delta_log`。
  S3 的 ListObjectsV2 和 HDFS 的 `getListing` 都支持从某个名字之后开始。
- 路径规则和 SDK 的本地规则相同：相对路径、只有普通段、最多 32 段、最多 4,096
  字节。Host 再检查一遍，并在根下拼接：HDFS 拼路径，S3 拼 key。
- 成员编号由 Host 在每个 Job 里按顺序分配，最多到该操作的成员上限。Read 只能
  引用本 Job 已经 Observe 过的成员。

### 3.3 Host 一侧

- 把 HDFS 和 S3 后端从“每操作一个文件”改为“每操作一张成员表”，大小受第 4 节
  的成员上限约束。
- **S3：** Observe 发一次 HEAD，取得 ETag、versionId 和长度。之后每个 Read 都是带
  `If-Match` 和 versionId 的范围 GET。
- **HDFS：** Observe 调一次 `getBlockLocations`，记录文件 ID、长度和块标识，同一
  操作内复用。之后每个 Read 都按这份块计划从 DataNode 读，块标识或长度不符就以
  `sourceChanged` 失败。
- 列表结果不当作成员见证。成员见证总是来自 Observe：S3 的 ListObjectsV2 不返回
  versionId，现有的 HDFS 列表也不取块位置。
- 范围服务目前是一份 `BoundFile`（`crates/prisena-format-plugin-host/src/range_service.rs`），
  要扩成按作用域检查路径的成员表。Core 在 Job 开始时不再预先观察文件：表根本身
  没有可比较的见证（S3 没有目录），成员见证在 Job 里逐个产生。

### 3.4 SDK 一侧

- 新增 `RemoteTableAccess`，实现与 `NativeAccess` 相同的捕获接口：
  - `list` 发 List，返回远端目录项；
  - `open` 发 Observe，返回远端成员（编号、长度和修订串），不再是描述符；
  - `read_member` 发 Read。
- 成员见证改成两种：本地仍是 `fstat`，远端是修订串加长度。远端不做每 64 KiB 的
  重新检查：每个 Read 本身就以成员见证为条件。
- 捕获仍在现有的阻塞任务上运行；远端读在这个任务里等待通道回复。
- 本地的 inode 别名检查改为远端身份：HDFS 按文件 ID，S3 按 key。同一文件 ID 出现
  在两个路径下时拒绝。

## 4. 预算

ADR-0299 的操作上限加三个维度：成员数、列表页数、目录项数。Worker 策略里已有的
三个字段改为真正执行，Host 与 Worker 使用相同的数值。

| 操作 | 时限 | 请求 | 源字节 | 成员 | 列表页 | 目录项 |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Open | 60 s | 8,192 | 512 MiB | 2,048 | 64 | 32,768 |
| LiveRead（Preview） | 60 s | 2,048 | 256 MiB | 2,048 | 0 | 0 |
| Query | 300 s | 20,000 | 2 GiB | 2,048 | 0 | 0 |

- 时限、请求数和字节数沿用现有数值。新的三个维度取 Worker 策略里已经写好的值。
- 列表只在 Open 时发生。Preview 和 Query 读取 Open 时冻结的成员，用到的成员在
  该 Job 里重新 Observe。
- 四种格式现有的上限都落在这些数值之内：
  - Delta：1 次列表、最多 1,024 项、128 个元数据成员加 32 个行成员；
  - Paimon：3 次列表、合计 2,048 项、128 个成员；
  - Iceberg：不列表、最多 130 个成员；
  - Hudi：最多 32 次列表、512 项、257 个成员。
- 进程级上限不变：每个 Job 8 个活动读，每个进程 32 个。

## 5. 见证与一致性

- **成员身份**沿用现有的 `RevisionWitness`，每个成员一个。
- **表修订**是 Connection Revision、表根、选定版本和 Open 时读过的成员见证（按顺序）
  的哈希。它取代本地修订里的目录设备号和 inode。
- **钉住版本：**
  - 版本用到的成员按写后不变对待，每次读都以 Open 时的见证为条件。成员被替换或
    删除时，读取以 `sourceChanged` 失败，已保留的证据不变。
  - 指针文件（Delta 的 `_last_checkpoint`、Paimon 的 `LATEST`）只在 Open 时读，
    而且只作提示，和本地一样。
  - Open 之后不重新列目录。新的提交不使 Session 失效。
  - Open Latest 重新列目录、选版本，建立新的 Session。
- **收尾观察：** 不再对每个成员做 Job 收尾时的重新观察。条件读已经证明本 Job
  读到的每个字节属于 Open 时的成员。HDFS 允许追加写，但读取不会超过钉住的长度。
- **和本地的差别：** 本地在每次操作开始和收尾时重列 Required 目录，新的提交会让
  Session 失效。远端照做的代价是每个 Job 重新列目录（S3 每 1,000 项一页），而且
  和“钉住版本”的语义冲突。这是第 8 节的第 3 项。

## 6. 各格式需要什么

| 格式 | Open 的列表 | 路径 | 版本 | 远端要换掉的本地假设 | 顺序 |
| --- | --- | --- | --- | --- | --- |
| Delta | `_delta_log` 一层，最多 1,024 项 | 只有相对路径，`:`、开头的 `/` 或 `..` 会让整个 Open 失败 | 列表里最高的版本：checkpoint 加最多 64 个连续提交 | inode 别名检查；deltalake-core 1.1.2 的根 URL 必须是 `file:///` | 第一 |
| Paimon | 根、`schema/`、`snapshot/` 三层，合计最多 2,048 项 | 只有相对路径；外部路径拒绝 | `snapshot/` 里最大的合法快照 | inode 别名检查；列表见证必须等于成员见证 | 第二 |
| Iceberg | 不列表 | 绝对 URI；目前只接受根内的 `file:` 路径 | 所选元数据 JSON 的当前快照 | URI 到表根的映射；元数据 JSON 上限 64 KiB | 第三 |
| Hudi | `.hoodie` 加整棵表树，最多 32 次、深度 8、512 项 | 只有相对路径 | 最新完成的写入 instant | 递归列表；`.hoodie/archived` 必须为空 | 最后 |

- **Delta：** 远端工作是 `RemoteTableAccess`、远端见证，以及 deltalake-core 的根
  URL。它的 Parquet 字节已经来自 SDK 的范围读，存储 URL 只是名字；能否用合成的
  `file:///` 根配远端字节，需要先做一个小的验证。真实表的 `_delta_log` 常常保留
  几千个文件，所以要用 `_last_checkpoint` 加 `start_after` 只列 checkpoint 之后的
  部分；否则 1,024 项的上限会拒绝很多真实表。
- **Paimon：** 没有第三方 provider，三次列表都很小。风险在快照过期：过期会删除
  旧文件，钉住的 Session 读到被删的成员时会失败。
- **Iceberg：** 真实表的元数据里是绝对 URI（`s3://bucket/warehouse/...` 或
  `hdfs://nn/...`）。要把 URI 的 scheme、authority 和路径前缀映射到绑定的根，
  根外的拒绝。真实的元数据 JSON 常常超过 64 KiB。元数据文件由用户在远端
  Explorer 里选。
- **Hudi：** 行路径要列出整棵表树，加上 `.hoodie/metadata`，很可能用完 32 次列表
  的预算；长期运行的表的 archive 不为空，行读取会被拒绝。这两点是从代码推断的，
  没有测过。

## 7. 被取代或修改的条款

| 条款 | 处理 |
| --- | --- |
| ADR-0244 第 1 项：不做远端表 Open | HDFS 和 S3 部分取代；副本、Catalog 和 SFTP/FTPS 不变 |
| ADR-0244 第 2、3 项：远端标记只作提示 | 某格式在某协议上有远端 Open 之后，按 ADR-0190 的规则，它的标记在该协议上变为可识别；SFTP/FTPS 仍只有提示 |
| ADR-0188、0213、0214：表格式只读本地 | 每个格式上线远端时修改它自己的范围 |
| ADR-0298：远端目录类型以后再定 | 本设计给出形式，决策记录落实它 |
| ADR-0299：操作上限 | 新增成员、列表页、目录项三个维度及数值 |
| ADR-0242：单文件捕获副本 | 不变 |
| `docs/PRODUCT_MAP.md`、`docs/HDFS_REMOTE_READING.md`、`docs/PLUGIN_NATIVE_LIFECYCLE.md`、`README.md` 和四份表格式计划里的“远端表不做” | 实现各阶段时改写 |

## 8. 需要所有者决定的事项

每项都给出推荐，推荐的选项写在前面。

1. **协议范围。** 只做 HDFS 和 S3（推荐）；或者同时给 SFTP/FTPS 做目录副本，这需要
   修改 ADR-0242。
2. **第一个格式。** Delta（推荐）；或者 Paimon，它没有第三方 provider，但要列三层目录。
3. **一致性模型。** 钉住 Open 的版本，每次读以成员见证为条件（推荐）；或者和本地
   一样，每个 Job 开始和收尾时重新列出 Required 目录。
4. **根外路径。** 一律拒绝（推荐）；或者允许同一 Connection 下的其他前缀，需要用户
   确认。
5. **预算。** 按第 4 节新增三个维度并采用表中数值（推荐）；或者先只执行成员数。
6. **识别。** 在 HDFS 和 S3 上，只用目录自己的列表识别表标记，不额外探测，再加
   Open As（推荐）；或者继续只给提示，只能用 Open As 打开。
7. **版本选择。** 只打开最新版本，和本地一致（推荐）；或者同时支持打开指定的历史
   版本。
8. **Iceberg 的元数据。** 在远端 Explorer 里选元数据文件（推荐），并把 64 KiB 的
   JSON 上限提高到 1 MiB；或者保持 64 KiB。

## 9. 实现工单拆分

| 工单 | 内容 | 前置 | 规模 |
| --- | --- | --- | --- |
| T0 决策记录 | 第 8 节的决定；部分取代 ADR-0244、修改 ADR-0299 | 所有者决定 | 小 |
| T1 契约 | 范围帧 v3、`remoteDirectory` 来源、作用域、成员表、失败码、三个预算维度；写进 `ARCHITECTURE.md` 和 `PLUGINS.md` | T0 | 中 |
| T2 访问层 | HDFS 和 S3 后端支持每操作多个成员、Observe、条件读、`start_after`；执行三个预算维度 | T1 | 中 |
| T3 Host 与 Core | 表范围服务；Core 绑定表根、检查路径、记录表修订；Explorer 的 Open As | T1、T2 | 中 |
| T4 SDK | `RemoteTableAccess`、远端成员与见证、`read_member` 走通道、远端的验证策略 | T1 | 中 |
| T5 Delta 远端 | Delta 的 Open、Preview、SQL；deltalake-core 根 URL 的验证；回环、HDFS SIMPLE 和 S3 fixture 测试 | T3、T4 | 大 |
| T6 关口 | Delta 在 HDFS 和 S3 上的原生验收与现行文档 | T5 | 小 |
| 后续 | Paimon、Iceberg（URI 映射与 JSON 上限）、Hudi，各自一个阶段 | T6 | 各为中到大 |

T2 和 T4 改动的目录不重叠，T1 合入后可以并行。

## 10. 风险

- **deltalake-core 的根 URL。** 它要求 `file:///`。如果合成的根 URL 和远端字节不能
  配合，Delta 要改走自己的读取路径，T5 的规模会变大。
- **真实表的规模。** 现有上限来自本地 fixture。长期运行的表有几千个日志文件和很多
  小文件，可能先撞到 1,024 项的列表上限或 Open 的 8,192 个请求。
- **快照过期和 vacuum。** 它们会删除钉住版本用到的文件。Session 以 `sourceChanged`
  失败，这是如实的结果，但用户需要 Open Latest。
- **Host 的负担。** 多成员的 Query 会让 Host 打开更多连接；每个 Job 8 个、每个进程
  32 个活动读的上限仍然适用。
- **S3 兼容端点。** AWS S3 是强一致的，兼容端点不一定。条件读能发现被替换的对象，
  发现不了列表的滞后；钉住版本的模型不依赖列表的一致性。

## 11. 核查依据

- 表插件与 SDK：`crates/prisena-plugin-sdk/src/local_table.rs`（`SourceAccess`、
  `TableInputLimits`、Required 验证）、`table_member_reads.rs`、`local_source.rs`；
  `crates/prisena-format-worker-runtime/src/local_tree.rs`、`source.rs`。
- 各格式：`plugins/formats/{delta,iceberg,paimon,hudi}/native/src/`；
  `crates/prisena-delta/src/budget.rs`（`max_log_entries` 1,024、`max_commits` 64）、
  `crates/prisena-delta/src/path.rs`；`plugins/formats/paimon/native/src/input.rs`
  （128 个成员、3 次列表、2,048 项）。
- 访问层与通道：`crates/prisena-storage-access/src/contract.rs`、`hdfs.rs`、`s3.rs`、
  `budget.rs`；`crates/prisena-format-plugin-contract/src/range_channel.rs`；
  `crates/prisena-format-plugin-host/src/range_service.rs`；
  `crates/prisena-core/src/range_job.rs`；`crates/prisena-model/src/remote_read_budget.rs`。
- 没有核查：真实表的文件数；deltalake-core 能否接受合成的 `file:///` 根；Hudi 的
  元数据表和 archive 对预算的影响。
