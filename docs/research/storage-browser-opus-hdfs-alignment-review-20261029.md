# Claude Opus 5.5：第二轮复审（HDFS 合入 main 之后）

日期：2026-10-29。仍是 Claude 桌面 Code 的独立会话 `local_9ec48035-7fee-47c4-80ff-508b7c921e51`，模型 Opus 5.5，Effort Max，只读复审。复审对象是[完整设计](storage-browser-complete-design-20261029.md)修订前的版本（UTF-8 47056 字节，SHA-256 `ec12b39c082433360e991cbbdef5cf67754feeeeb9ad88bc3c5d7ad81a44179c`）。本轮发现已经写进完整设计，见其第 19 节修订记录。

**本文是建议，不是已接受的 ADR、实现或 native 验收。** H 与 N 两组问题和对策是 Opus 自己的分析，没有经过独立审阅或对抗验证，也没有运行任何协议 fixture、native 应用或性能测试。

## 核对范围

- **代码基线**：main `a499f5eb`。`git diff --stat d9c76985..a499f5eb` 中以下文件没有变化：`workspace_root.rs`、`remote_discovery.rs`、`connection_registry.rs`、`workspaceRootReducer.ts`、`src/components/explorer/`。
  - 有变化的 `crates/prisena-core/src/host.rs`、`source_authority.rs`、`src-tauri/src/host.rs`、`nativeInspectorApi.ts` 来自 #793、#738、#765、#748，与浏览器无关。
  - 因此第一轮核实过的浏览器代码事实仍然成立。
- **HDFS 状态**：政策和协议组件已经合入，应用尚未接入。
  - ADR-0220–0231 和 [HDFS Connections](../HDFS_CONNECTIONS.md)、[HDFS Reader](../HDFS_READER.md)、[HDFS remote reading](../HDFS_REMOTE_READING.md)、[实现计划](../HDFS_IMPLEMENTATION_PLAN.md) 已发布。
  - 代码只在 `spikes/` 下。
  - 应用的 Connection、凭证输入和远程传输仍然只有 S3（HDFS_CONNECTIONS.md:3）。
  - 目录发现属于实现计划的 Stage E，尚未实现（HDFS_IMPLEMENTATION_PLAN.md:194）。
- **本轮直接核对的资料**：
  - [ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)、[ADR-0226](../decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)、[ADR-0227](../decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)、[ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md) 及上述四份指南；
  - 仓库中 vendored 的 Hadoop 源码 [DFSUtilClient.java](../../spikes/hdfs-dn-coexistence/integration/upstream/hadoop/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSUtilClient.java) 第 334–341 行。
  - 文中注明“第一轮核验”的事实，依据的是第一轮已完成的事实核验（Hadoop 3.5.0 `dbcc7cd` 源码），本轮没有重做。

## 补充核对：main 前进到 eca77401 之后（同日）

本组文档撰写期间，主检出的 main 从 `a499f5eb` 前进到 `eca77401`（#862–#911，其中包括 HDFS 的 #865、#871、#874、#877、#885、#887–#894、#900、#902、#904、#906、#911，以及 [ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)）。本文其余部分的文档行号仍指 `a499f5eb`。补充核对的结果如下。

- **HDFS 文档**：
  - HDFS remote reading 只在开头增加了 10 行，并把 “Selected MIT owner” 改为 “Selected Rust Kerberos owner”；发现、额度和 RPC 白名单的文字没有变化。
  - HDFS Connections 改为按状态分节。
  - ADR-0232 把客户端和认证定为纯 Rust，HDFS 的应用接入在独立 worktree 中推进。
- **浏览器代码**：
  - 以下文件仍未变化：`workspace_root.rs`、`remote_discovery.rs`、`src-tauri/src/host.rs`、前端 reducer/Explorer/`nativeInspectorApi.ts`。
  - `connection_registry.rs`、`application_settings.rs`、`remote_roots.rs` 和 `crates/prisena-core/src/host.rs` 为 HDFS 设置与 Connection 编辑做了修改。S3 的发现命令（包括 `open_mounted_root`）对 HDFS 返回 `unsupportedProtocol`。
  - Host 仍然没有调用 `admit_completion`：定义在 `connection_registry.rs` 第 2391、2531 行，调用只出现在测试里。
- **HDFS 应用状态**：
  - 已实现：协议化的 Connection 设置（local V6/portable V5）、路径编辑、native keytab 输入（#871、#877）；
  - 仍未完成：native 凭证验收、Connection Check、Mounted Root Check、目录发现、识别/激活，以及读取的应用路径。
- **H1 已不只是规格风险，而是已合入代码的缺陷**：
  - **位置**：`crates/prisena-hdfs-nn/src/listing.rs` 第 387 行，在 `listing_preflight` 中，用 `s.name.as_bytes() <= previous` 同时检查批内顺序和续列 marker，违反时返回 `Failure::Protocol`。这是 Rust 对 `[u8]` 的无符号字典序，而 NameNode 按 Java 有符号字节序返回子项。
  - **失败序列**：目录里同时有 `报表.parquet` 和 `a.parquet`。NameNode 先返回 `报表.parquet`（首字节 0xE6 在有符号序中是负数，排在前面），第二项 `a.parquet` 在无符号序下 `<=` 前一项，于是整批被判为 Protocol 错误。前缀相同、在非 ASCII 与 ASCII 字节处分叉的名字（例如 `ab` 与 `a中`）也会触发。
  - **影响与级别**：目录发现尚未接入界面，目前没有用户可见影响；但接入之后，凡是中英文名并存的目录都无法列出，按核心能力不可用定为 P1。
  - **修复**：改为有符号字节比较（逐字节按 `i8` 做字典序比较），并补充中英文混排与共同前缀的单元测试（对应 B25）。修复属于 HDFS 轨道，本轮没有修改代码。

## 结论

完整设计可以作为实施基线。第一轮的主要问题已基本吸收，本轮没有新的 P0。

剩下的问题集中在一处：完整设计写作时，HDFS 还按 ADR-0213（现 ADR-0221）的 token 模型描述；而 main 上的 HDFS 已经改为 service-only GSSAPI（ADR-0224）和单 Job Reader 角色（ADR-0228），选定了 observed-witness validation（ADR-0226），也写定了发现与激活契约（ADR-0227、HDFS_REMOTE_READING 的 Discovery 一节）。下列五处需要在 HDFS 自动同步上线之前对齐：H1–H3 写进 HDFS 契约，H4、H5 由 owner 决定。

## HDFS 对齐

| ID | 级别 | 问题 | 依据 | 建议 |
| --- | --- | --- | --- | --- |
| H1 | P1 | 续列比较器没有写明。按常规的无符号 `[u8]` 实现，会让中英文混排的目录列不出来 | HDFS_REMOTE_READING.md:80 只写了 “strict lexicographic … reject non-progress”；Hadoop 子项顺序与 startAfter 都用 `SignedBytes.lexicographicalComparator()`（DFSUtilClient.java:334–341），≥0x80 的字节排在 ASCII 之前 | Adapter 声明“Java 有符号字节字典序”，并冻结在 capability epoch；进度检查只在 HDFS 序下进行；加验收 B25 |
| H2 | P1 | HDFS 发现若先于浏览器重构落地，会把旧的截断上限和持锁 I/O 写死 | HDFS_REMOTE_READING.md:82 要求保留 10000/5000/1024/256/20000；Stage E 准备直接加 Root discovery；NN attempt 15 s、connect 5 s，另加 KDC 获取 | 浏览器第 1 步（契约、锁外 I/O、OperationSlice、三段式授权、resident/pinned）作为 Stage E 的前置；HDFS 发现操作行（15 s、64 批、192 次 attempt、64 MiB；每批 ≤4096 条 status；帧 8 MiB/解码 16 MiB）直接作为 Slice 参数；旧计数上限只能在 HDFS 指南修订之后由 BrowserPolicy 取代 |
| H3 | P1 | BrowserPolicy 没有挂在 HDFS 全应用聚合控制器下面 | HDFS_READER.md:40、HDFS_REMOTE_READING.md:62：全应用 4 条 NN 通道、256 MiB，其中 Host 发现数据 32 MiB；排队时间计入原 deadline | Browser 的 HDFS 预算是聚合控制器的子账户；后台校准最多用 1 条 NN 通道，并且不占最后一条；先在 Browser 层拿到通道预留，再创建 Slice |
| H4 | P1 | “自动校准”与 HDFS 的“explicit retry”在文本上冲突 | 每个 Host 发现操作都要获取 NN 服务凭证（ADR-0224 第 2–3 条）；HDFS_CONNECTIONS.md:44 规定 KDC/endpoint 超时后 “explicit retry” | 需 HDFS owner 决定：激活观察即同意在预算内周期性发起新的发现操作；KDC 超时退避重试；认证类失败（预认证失败、kvno 不符）不自动再试；NN 权限拒绝进入暂停；每个 Binding 设 KDC 获取预算。若不同意，HDFS 只做显式操作加手动刷新 |
| H5 | P1 | 配置编辑后的 Rebinding 与 “rebuild unchecked” 不一致 | HDFS_CONNECTIONS.md:15、31：access 编辑后 Root 以 unchecked 重建；检查、挂载、浏览才是显式访问 | 重建后进入 `Rebinding(AwaitingActivation)`；保留旧投影并标“配置已更改”；该 Root 内的下一个浏览手势激活新代次；S3 同样处理 |
| H6 | P2 | HDFS 凭证用语已过时 | ADR-0224 替换了 ADR-0221 第 3–6 条和第 9 条；ADR-0224:38 写明 “no per-ticket server-cancellation promise”；ADR-0228 规定凭证只交给 Reader 角色 | 删除 “token cleanup / best-effort token cancel”；HDFS 清理改为本地 retire/join，并披露已签发凭证在签发方到期前仍可能有效；Format Worker 不持有任何 HDFS 凭证；ADR 引用改为 0220/0221 |
| H7 | P2 | §13 写的是 HDFS 来源保证“仍按并行工作独立决定”，实际已经选定 | ADR-0226：observed-witness validation | 引用 ADR-0226，写明冻结的内容 witness、逐 range 的 NN 复核、最终 fence、range 在最终成功前只算 provisional；它不是原子读、snapshot 或内容摘要 |
| H8 | P2 | HDFS 上没有适合单名 probe 的 RPC | HDFS_REMOTE_READING.md:45：白名单只有 getListing 和 getLocatedFileInfo | 浏览不使用 getLocatedFileInfo。单批命名空间一致性（第一轮核验：FS 读锁）只能在经 HDFS cohort 资格化后，才作为区间缺失的依据；资格化之前按 ServerReported 处理。确需单名 stat，由 HDFS 走其 gate 增加不带位置的调用 |
| H9 | P2 | getListing 的几种特殊返回还没写进 Driver 契约 | 第一轮核验：路径已是文件时返回一条 EMPTY_NAME；不存在时返回 null；symlink 遍历抛 UnresolvedPath | 映射为目录被替换、不存在、拒绝；子目录 fileId 变化时 directory binding epoch 加一 |
| H10 | P2 | 若干 HDFS 小项未落到文档 | HDFS_CONNECTIONS.md:17 不持久化发现引用；第一 cohort 只有扩展名提示加 Open As；HDFS_REMOTE_READING.md:76 规定 deadline 包含排队与凭证准备，attempt 截到 Generation 剩余寿命 | 磁盘索引不用于 HDFS；v1 不做 marker probe；DispatchTicket 冻结来源专属的完成规则；T_pass 估算扣除 KDC 获取时间 |

## 完整设计的其他问题

| ID | 级别 | 问题 | 建议 |
| --- | --- | --- | --- |
| N1 | P2 | §6.2 对不可续列来源只给首个可保留窗口，比现在 Local 能加载到的 5,000 条可见更少 | 背压期限按来源区分：Local 在观察期间可持有目录流前向续读，计入 FD 预算；BrowserPolicy 增加“可达范围不低于现状”的验收 |
| N2 | P2 | Quarantined 达到上限时暂停整个 Adapter，范围过大 | 按 Connection/endpoint 暂停；进程级上限只作最后兜底 |
| N3 | P2 | “确认 watcher 开始接收”无法观测 | SinceNow 启动的流不发 HistoryDone（第一轮核验），只能以 `FSEventStreamStart` 的返回值为准；之后用 Flush 冲刷 latency 缓冲 |
| N4 | P2 | directory binding epoch 的可检测范围没有写明 | 只有 Local（dev/ino/birthtime）和 HDFS（fileId）能检测；S3 prefix、SFTP v3 和跨连接的 FTP 都检测不到 |
| N5 | P2 | 大范围多选会撞上 pin 上限 | 有序来源用“锚点 + key 区间”表示选择，不逐条 pin |
| N6 | P2 | 第一轮的几项建议没有落到文档 | S3 目录桶、encoding-type=url、FTPS 是否允许回退明文（作为 D7 必答项）、Host→UI 错误分类合并（workspace_root.rs:822–838）修复 |

## 顺序建议

1. 浏览器第 1 步先于 HDFS Stage E，或者两者放进同一个 PR 序列；H1–H3 写进 HDFS 发现契约。
2. 第二个原型改为 Local FSEvents + RootHandle（第 2 步的阻断项）。HDFS 发现 Driver 随 Stage E 在 HDFS cohort 中验证。FTP/SFTP 协议原型放到第 4 步之前。
3. H4、H5 由 owner 决定之前，HDFS 浏览按“显式操作 + 手动刷新”交付。

## 新增验收

| ID | 场景 | 必须观察到的结果 |
| --- | --- | --- |
| B25 | HDFS 中英文混排目录，批内与批边界都跨越有符号/无符号序的差异 | 完整列出，不判乱序或 non-progress |
| B26 | 子目录 fileId 变化、路径变为文件、路径不存在、路径含 symlink | 分别正确映射，不出现名字为空的子项 |
| B27 | 4 条 NN 通道被 Reader 与多个窗口的发现争用 | 前台有保留通道；Slice 不在排队中耗尽 deadline |
| B28 | 自动校准中注入 KDC 超时、预认证失败、NN 权限拒绝 | 只有超时会退避重试；KDC 请求次数有上界 |
| B29 | 已激活的 Root 被编辑 access | 没有用户手势时，不发生任何 KDC/NN/HTTP 访问 |
| B30 | 发现进行中 Generation 到期 | 不再派发新批次；晚到的批次按 ticket 规则拒收；投影标为 Partial |

## 对第一轮评审的更正

- 第一轮在取消结算中写了“HDFS drain 后 best-effort token cancel”。这是 ADR-0221 的旧路线；ADR-0224 已经撤销服务端逐票取消。
- 第一轮把“Host 不发 needBlockToken=true”写成笼统的禁止项。现在应收窄为：浏览器的列举、识别和 probe 不请求任何位置或 token 信息。Activation、准备观察和 Reader 的观察由 HDFS 来源契约管理（ADR-0226、ADR-0228）。
- 第一轮建议 HDFS 白名单包含 getFileInfo；HDFS 实际选定的是 getListing 加 getLocatedFileInfo，浏览器应适配这一选择（H8）。
