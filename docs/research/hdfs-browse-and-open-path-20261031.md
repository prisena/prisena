# HDFS 轨道审计与 WP-H2 / WP-H3 执行路径

日期：2026-10-31。lane：`hdfs`。

状态：设计调研，已由协调者按 owner 授权委托（2026-10-31）采纳：政策决定 D-H1 至 D-H16 记录在 [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)，工作包卡片 HD-0 至 HD-16 已压缩并入[执行计划](storage-browser-execution-plan-20261029.md)第 4 节。本文不是 ADR、已实现能力或 native 验收。

**入库说明（2026-10-31）**：协调者按推荐采纳了全部决定，只改了一处，即 D-H13：插件声明的新来源 `readerRange` 不与 WP12d 的 schema v11 同批加入，改为由 HD-14 引入，声明 schema 升到 v12。理由是 WP12d 已在实现 v11（只加 `capturedCopy`），而 `readerRange` 要到 HD-14 才有运行时支撑。下文第 5.2、11.3 节仍保留调研时的推荐，并在对应位置加了说明。入库时另修正了链接，并把第 6 节的措辞调整为防御性的写法；其余正文保留调研时的基线与行号。

- **基线**：main `6b3373ea`（参考仓库 `.claude/worktrees/sb-main-ro`）。
- **并行分支**：WP11b `sb/wp11b-ftps-connections`（未合入，FTPS 占用 local V8 / portable V7）。WP11b 已于 2026-10-31 以 #937 合入 main（`893bc680`）。
- **读过的材料**：
  - 计划与契约：`docs/HDFS_IMPLEMENTATION_PLAN.md`，以及 `HDFS_CONNECTIONS`、`HDFS_READER`、`HDFS_REMOTE_READING`、`HDFS_ACCOUNTING`、`HDFS_CONTROLLED_DATANODE` 五份指南；
  - 决策：ADR-0220/0221/0224–0228/0230–0232、ADR-0235–0240；
  - 研究：`docs/research/hdfs-*` 中的集成、验证与设计记录；存储浏览器的完整设计、执行计划，以及 `ARCHITECTURE.md` 的 HDFS 子节；
  - issue：#752、#760、#786、#763、#758、#759、#812、#813、#814、#804、#788、#824、#826、#830、#832、#839、#840、#850、#787、#769、#912（只读）；
  - 代码：`crates/prisena-hdfs-*`、`crates/prisena-core` 的 HDFS 部分、WP-H1 Driver、Reader 基础代码、`src-tauri` 与前端的 HDFS 入口。
- 推断都标“（推断）”。

## 0. 结论摘要

**推荐：把 Stage C 拆成 Host 侧的 C1 和 Reader 侧的 C2，先走“Check → 浏览 → Open”的纵向切片；把开放式的“qualification”门改成有限、可测的判据；被中止的异常序列验证不重跑，同等保证改由新的进程内防御性一致性测试提供。**

- **浏览只用 Host。** 浏览只需要 Host 侧的 KDC 获取和 NN GSS（ADR-0227/0228）。
  - WP-H2 的验收本身就要求 Host 不连任何 DataNode。
  - 现行计划却让 WP-H2 依赖整个 Stage C，其中 Reader 的投递与隔离只服务读取。
  - 拆开以后，WP-H2 只等 C1 与 Stage E 的剩余部分。
- **已就绪的部分。** 设置与 keytab 输入、Host 获取组合、NN 列举传输、WP-H1 Driver、Reader 启动、私有编码，都已经合入 main。
  - 这些部件都“故意没有调用方”，有的连构造器都没有，例如 `DriverTaskQualification` 和 `ImportedHostFormatPartition`。
  - 应用层仍没有任何 HDFS 网络入口。
- **主要障碍是完成判据。** 例如“TaskCell/runtime/panic/native qualification”“LLVM/allocator 级证明”，这些要求没有有限的完成标准。
  - 推荐改为：编译期 pin、运行期 Layout 探针、账本与任务回到基线的测试，再加一份书面的残余风险说明（D-H2）。
- **安全测试的重新安排。** 2026-10-27 被平台安全审查中止的，是 MIT 路线上一次子代理异常序列验证。ADR-0232 已经把它的对象（MIT C 库）替换掉了。
  - 推荐：保持那份草稿不动，也不重跑。
  - 同等保证改由新的确定性单元测试提供：在进程内，用虚构密钥，对 Prisena 自己的 Rust 状态机做一致性检查（D-H9）。
  - 另外，在自有 Docker fixture 上改服务端配置，测试降级被拒（第 6 节）。
- **路径规模。**
  - 到 WP-H2：8 个实现 PR，另加 1 个文档/决策 PR。
  - 从 WP-H2 到 WP-H3：再加 7 个 PR。
  - 可并发的 HDFS 构建型 Agent 为 2–3 个。实际上限是磁盘：现有两个 worktree 的 target 分别为 117 GB 和 109 GB，可用空间 90 GiB。
  - 与 WP11b、WP12、WP-F、WP-L 共享多个文件，见第 11 节。
- **owner 本人必须决定的事项：无。** owner 仍要执行 native 验收。这是证据，不是决定，其中包括 10-28 推迟的测试 vault 正向导入。

## 1. 问题与约束

### 1.1 目标

1. **WP-H2**：在 opt-in 的存储浏览器新路径（`PRISENA_STORAGE_BROWSER=1`）上启用 HDFS 浏览，包括：
   - Connection Check、Mounted Root Check；
   - 目录浏览与手动刷新，自动校准随后按 D3 启用；
   - D4 规定的编辑后重绑定；
   - 在一次性的 Hadoop 3.5.0 fixture 上通过 native 验收。
2. **WP-H3**：把浏览器的两种选择意图接到 Activation Observation 与 Open As，并打开单个 HDFS Parquet 文件，即 HDFS 计划的 Stage F。
3. **范围外，只给后续估计**：Stage G（Preview 等 live read）、Stage H（SQL）、Stage I（应用与发行 cohort）。

### 1.2 不可变约束（owner 亲自决定，本 lane 不改）

- **#752 范围（2026-10-26）**：
  - 原生 `hdfs://`，第一期就要 Kerberos；
  - 不接受 WebHDFS、HttpFS、网关或整文件下载作为替代；
  - 第一 cohort：macOS Apple Silicon、Hadoop 3.5.0、单 NN、普通多副本文件。
- **ADR-0224**（owner：“接受提案，继续实施（推荐）”）：
  - service-only GSSAPI；
  - 每个操作从原 Binding 重新获取，“no Session or cross-operation credential cache”（第 2 条）；
  - 受控 DataNode 由 operator 安装。
- **ADR-0230**（owner：“允许独立双端口，旧算法仅限普通客户端（推荐）”）：Prisena 只连受控 DN 的 GSS 端口。
- **ADR-0231**（owner）：受控 Java cohort 由 operator 维护。
- **ADR-0232**（owner，2026-10-28）：客户端与认证用纯 Rust，不用 JVM、MIT/Heimdal 或系统 Kerberos。对已停止的验证，“neither resumes it nor silently waives the corresponding required assurance”（`docs/decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md:97-99`）。
- **2026-10-31**：
  - owner 授权协调者按推荐决定 HDFS 轨道上仍开放的政策；
  - native 验收仍由 owner 执行（#912，10-31T12:21）。

### 1.3 可在授权内细化的约束（委托决定的 ADR）

- ADR-0225：只用 enctype 20，两条链路 auth-conf，不回退。
- ADR-0226：closed-file observed witness。
- ADR-0227：显式 Connection、Check、Open As 与新鲜 witness。
- ADR-0228：每个 Job 一个同二进制 Reader。

这些都是“selected under standing delegation”。本 lane 只细化执行判据，不推翻其中任何安全边界。

### 1.4 仓库约束

- 跨 WebView 的类型只在 Rust 中定义。
- 秘密不进 WebView。
- 没有依赖决策，不新增依赖。
- 存储浏览器的 `contract.rs`/`wire.rs` 只能经 CR 修改。
- 不放宽 Tauri 权限。
- 不用 Browser Mock 声称 native 已验证。
- 每个 PR 跑完 AGENTS.md 验证矩阵；仓库没有 CI。

### 1.5 资源约束（2026-10-31 实测）

- **磁盘**：
  - 可用空间 90 GiB（`df`：926 Gi 中已用 811 Gi，占 90%）；
  - `sb-wp11b/target` 为 117 GB，`sb-wpp/target` 为 109 GB，主检出的 `target` 为 20 GB。
- **Docker**：已缓存 `prisena-hdfs-proof:20261026-k761`，摘要 `e888589115c8`，1.46 GB，内含 Hadoop 3.5.0 与 Temurin 17.0.18+8；另有 `rust:1.98.1-bookworm`，1.46 GB。
- **构建型 Agent**：协调者限定同时最多约 3 个（#912，10-31）。

## 2. 现状：各 Stage 的准确状态

### 2.1 总表

分类标签：

- **[决策]**：需要政策选择。
- **[证据]**：需要 fixture、native 运行或资格记录。
- **[实现]**：需要写代码。

| Stage | 已合入（提交 / PR）与证据 | 未完成的 gate |
| --- | --- | --- |
| A 冻结设计与证明接缝 | 政策：`a235ecae`（#778，ADR-0220/0221）、`30bc002d`（#801，ADR-0224）、`4d5af56f`（#805，0225）、`3647de00`（#807，0226）、`c84218b1`（#811，0227）、`466df2da`（#816，0228）、`dc1bcb61`（#827，0230）、`02f73822`（#843，0231）、`721e79ed`（#859，ADR-0232）。浏览器对齐：`89b21e21`（#915，WP-H0） | [决策] #760 的集成门、证据矩阵与停止条件，issue 中 0 条评论；[决策] WP-H0 留下的 5 个待决点（#912，10-29T10:52）；[决策] D3 的数值；[决策] Stage C 的拆分与各 gate 的有限判据 |
| B 受控依赖 cohort | `fbc9bf7f`（#856，Linux Docker 纯 Rust AS/TGS 与 NN/DN 隐私读取，PASS）、`98d4ca1b`（#865，受控 krb5 1.0.0 根 patch）、`2ae1dab3`（#874，auth 叶子与 Docker cohort）、`87b2c383`（#879）、`f9f28471`（#887，16 MiB 上限内付费，Docker 峰值 10,782,403 B）、`b5975885`（#892，provider v7 服务胶囊）；v8 MSRV 修正写在 `third_party/krb5/README.prisena.md` | [证据] provider 的 strict-driver 重放与原始测试“remain required / remain unrun”（`third_party/krb5/README.prisena.md:37,74`）；[证据] 应用二进制不链接 GSS/Kerberos framework（`otool -L`，未记录）；[实现] DN 传输只在 spike 中（`spikes/hdfs-pure-rust-client/integration-client/src/dn.rs`） |
| C 凭证与保护 | `d6bae1d4`（#871，V6/V5 设置）、`829dee68`（#877，native keytab 导入与编辑）、`7a9f43fa`（#889，Host 单例账本）、`b2851596`（#890，caller 付费与 Docker 目录传输：Check、getFileInfo、getListing(false)）、`d71ec7b7`（#894）、`6f735ae2`（#900，Host 获取组合：supervisor、KdcIo、vault 读 hold）、`00eed995`/`b5975885`/`fa49b921`（#891/#892/#893，Reader 启动、胶囊、Job grant）、`74870a9c`/`510a53c8`/`ce4297de`（#902/#904/#906）；记录 `eca77401`（#911） | 见 2.2 |
| D source kernel | `14266eb3`（#885，file-observation 叶子与 mapped storage，Docker normal cohort）、`5310ec0e`（#895，Parquet 单 range owner ≤8 MiB）、#902/#904/#906 的读取账户；排除在外的 spike #809/#817/#823 | [实现] NN 没有 `getLocatedFileInfo`；`NnClient` 只有 getFileInfo/getListing（`crates/prisena-hdfs-nn/src/transport.rs:742,848`）；[实现] DN 传输 crate、Reader producer、逐 range 与最终 fence、drain；[证据] #788 的变异矩阵与故障矩阵从未执行；[决策] Host 观察是否取 block token（D-H12） |
| E Connection 与 Root 发现 | #871/#877（配置与编辑器）、`ac2427d1`（#888，NN 列举传输）、#890（Docker 目录 cohort）、`3a6c5ec2`（#914，有符号比较器）、`89b21e21`（#915）、`498cc5a7`（#920，WP-H1 Driver，只有 mock）、`fc81cdec`（#930，CR-1：IdentityUnverifiable、按 binding 路由）、`12008cec`（#932，WP7：HDFS → UnsupportedPath） | 见 2.3 |
| F 打开一个 Parquet | 只有基础件：file-observation、Reader 启动/胶囊/grant/range codec、SDK range_storage、Parquet 单 range owner | [实现] 应用层全部；[决策] 来源声明（D-H13）、Host 不取 token（D-H12）；[证据] Stage F exit |
| G/H live read 与 SQL | 无，只有 #902–#906 的账户与传输分配 | 全部 |
| I 应用与发行 | 无；正式集成只做了本地 Parquet/SQL 回归与 HDFS 表单显示（`docs/research/hdfs-foundation-formal-integration-20261029.md:108-111`） | 全部 |

### 2.2 Stage C 的细项

代码事实：

- **Check 没有调用方。** `begin_hdfs_check` 的调用点为零（`crates/prisena-core/src/connection_registry/hdfs_access.rs:269`），模块注释说明“没有 renderer 命令”（`:1-3`）。
- **只用一个 KDC，不支持主机名。** 只取 `kdc_endpoints()[0]`；主机名直接返回 `DnsNotImplemented`（`:302-317`）。
- **Check 的实际内容。** AS/TGS 的限额是 73 次交换、16 MiB、60 s（`:449-469`）；NN 连接用 `max_calls: 0`，即只握手、不发 RPC（`:474-503`）。
- **启动门没有构造器。** `DriverTaskQualification` 没有构造器（`hdfs_access/supervisor/process.rs:25-35`）；它要求 Tokio 1.53.1、Rust 1.98.1、future 与 Cell 的 Layout（`:352-367`）。
- **证明里没有实际 flags。** `CheckProof` 只带 `requested_flags`，没有实际的 context flags（`crates/prisena-hdfs-nn/src/lib.rs:226-233`）。
- **Reader 侧都被拒绝或缺失。**
  - Reader 的 Host partition 适配器“intentionally not implemented”（`crates/prisena-hdfs-auth/src/reader_supply.rs:3-5`）；
  - `ImportedHostFormatPartition` 没有构造器（`crates/prisena-format-worker-runtime/src/source_range.rs:59-62`）；
  - Worker 拒绝所有 Reader 供给（`job.rs:1510-1516`）。

未完成的 gate，按 C1/C2 分开（拆分见 D-H1）：

| 归属 | gate | 分类 |
| --- | --- | --- |
| C1 | native keytab 导入、替换、vault 读取与重启验收。owner 在 10-28 推迟了测试 vault 的准备（#752） | [证据]（owner 执行） |
| C1 | 开放 Host 获取进程驱动的启动门（`DriverTaskQualification`） | [决策] D-H2 + [实现] |
| C1 | Check 命令接线、typed 证明 wire、UI | [实现] |
| C1 | KDC 故障转移；有界 DNS，或者只用 IP 字面量 | [决策] D-H6/D-H7 + [实现] |
| C1 | NN 链路的篡改、重放、乱序、降级与时间异常矩阵（ADR-0224 第 58 行、ADR-0225 第 37 行）。唯一一次尝试已被平台中止 | [决策] D-H9 + [实现] + [证据] |
| C1 | 每 Binding 的 KDC 预算与认证暂停，落在 Host 获取层 | [决策] D-H5 + [实现] |
| C1 | 并发身份、vault 锁定与撤销、取消与 join 的测试 | [实现] + [证据] |
| C2 | Reader 在 Hello 之后的私有供给、ReaderFunding partition、Worker 侧 partition 构造与供给准入 | [实现] |
| C2 | Seatbelt 隔离的 native 运行与拒绝探针。基础验证记录写明：“Source code for a profile is not successful native confinement” | [证据] |
| C2 | Host 最终回执、Reader reap、孤儿处理 | [实现] + [证据] |

### 2.3 Stage E 的细项

代码事实：

- **Driver 只有 mock。** WP-H1 Driver“deliberately no production Runtime implementation”（`crates/prisena-core/src/workspace_browser/driver/hdfs/mod.rs:1-3`）。`Runtime`/`NameNode` trait 见 `:117-166`；`HdfsDriver::new` 只在测试中调用。
- **应用层拒绝 HDFS。**
  - `prepare_source` 中非 S3/SFTP 一律返回 `UnsupportedPath`（`crates/prisena-core/src/workspace_browser/application/source.rs:143-151`）；
  - Tauri 返回 `{"code":"unsupportedProtocol","subject":"hdfs"}`（`src-tauri/src/remote_roots.rs:545-552`）；
  - Check 返回 `unsupportedConnectionProtocol`（`src-tauri/src/connection_runtime.rs:221-222`）。
- **前端强制 unchecked。** HDFS 一律显示为 `"unchecked"`；`remoteOperations` 只给 S3 和 SFTP（`src/components/connections/ConnectionsSidebar.tsx:483,574,579`），并显示 `HdfsUnavailableNotice`（`:598`）。文案见 `src/i18n/en.ts:532`。
- **账户入口没有调用方。** `hdfs_account` 的 `begin_root`、`begin_discovery_operation` 都没有调用方（`crates/prisena-core/src/hdfs_account.rs:469,504`），也还没有浏览器优先级预留适配器（`docs/ARCHITECTURE.md:2346`）。
- **核心已为 HDFS 预留的位置。**
  - 调度：HDFS 固定为 `ExplicitAndManualOnly`（`workspace_browser/wire.rs:458-465`），后台识别对 HDFS 关闭（`browser/recognition.rs:147-151`）。
  - 额度：Slice 截到 `HDFS_DISCOVERY_CEILINGS`（`contract.rs:2296-2320`、`policy.rs:231-252`）。
- **新发现的潜在缺陷（启用自动校准前必须修）。** `AcquisitionPolicy::from_browser` 把自动获取的间隔取成了 `scheduler.rate_interval`，即 1 s（`driver/hdfs/policy.rs:148-149`）。
  - 自动请求的间隔是 `ceil(interval/count)`（`:268`）。在已采纳的 D8 值（4 次、1 s）下，一旦打开 `BudgetedWhileActivated`，自动获取间隔只有 250 ms。
  - 这应当是 `credential_interval`（60 s）或 D3 的专用数值。目前 HDFS 停在 `ExplicitAndManualOnly`，所以没有触发。

未完成的 gate：

- [决策] 准入 `getFileInfo`；不跨 Slice 续列；区间重列；叶子失败原因的拆分（WP-H0 第 1、2、3、5 点）。
- [实现] 生产 `Runtime`/`NameNode`（actor 任务持有 `NnClient`）、优先级预留适配器、`hdfs_source.rs`、`BrowserMountAccess` 的 HDFS 获取、Mounted Root Check、UI、HDFS 的 D4。
- [证据] Stage E exit：分页、取消、遍历与 symlink 拒绝、权限、编辑、多窗口；再加 WP-H2 在 fixture 上的 native 验收（B25–B30、无 `cmd=open`、atime 不变、Host 不连 DN）。

### 2.4 issue 记录与代码已经脱节

- **issue 停在 10-27。** #813、#814、#804、#788 最后更新于 10-27；10-28 改为纯 Rust 之后的进展只记在 #752 的评论中。
- **#804 仍按 MIT 写。** #804 的范围仍是 MIT krb5 1.22.2，而 ADR-0232 已替换 MIT 路线。
- **#760 无人回答。** #760 是 HITL grilling，至今 0 条评论；它要回答的正是本文第 5、6、10 节的内容。
- **#850 应关闭。** #850 的路线已被 ADR-0232 采纳，但 issue 仍开着。
- **#826 停滞。** 受控 DN 的正常重启用例 A、B 失败后没有提交，工作从 10-28 起停止。它只阻塞 #760，不阻塞 #788 或 #813（GitHub blocked-by 关系）。
- 整理方式见 D-H10。

### 2.5 被中止的验证：事实

- **唯一原始记录**：#804，2026-10-27T04:04:11Z：“The sub-agent's abnormal-sequence validation was stopped by platform safety review with a possible cybersecurity-risk flag. That validation remains stopped and has not been retried.”
- **它在测什么**：MIT 路线上一份“authentic-SASL draft”的异常序列部分。环境是私有 KDC、JDK 对端、两个身份。
  - 草稿未提交，产物路径已被覆盖，没有任何保留结果。
- **事后清理**：自有的 KDC 与控制进程、容器、临时凭证目录都已确认不存在；但“present absence does not prove timely earlier cleanup”。
- **之后的禁令**：#826、#832、#840、#850、#752（10-28）一再写明不重跑、不改写、不以正向原型替代；ADR-0232 也不恢复、不豁免。
- **至今没有任何 issue 提出如何产出这一保证。**

## 3. 关键判断

### 3.1 Stage C 混合了两种角色

- **现行定义。** 计划把 Stage C 写成：Host 获取、MEMORY keytab、TGT、NN/DN 服务凭证集，再加 Reader 的引导、隔离、私有供给、最终回执与 reap（`docs/HDFS_IMPLEMENTATION_PLAN.md:349`）。WP-H2 依赖“Stage C”整体（执行计划 WP-H2 卡）。
- **浏览只涉及 Host。** 按 ADR-0227/0228，Check 与发现都是 Host 操作，Host 不读 DN；凭证不交给任何其他进程。
- **结论。** Reader 的那一半与浏览毫无关系，却挡住了浏览。
- **ADR-0224 第 58 行的激活前置清单**，按角色分开看：
  - 与 Host 相关：缺失/错误/过期身份、时间异常、降级、篡改/重放/乱序、锁定/撤销、取消/join、双身份隔离。
  - 只属于 Reader：“private bounded transport”与“late supply”。
- **推荐（D-H1）**：Host 角色在 C1 满足后即可激活，Reader 角色在 C2 满足后激活。安全边界不变：凭证仍只在 Host，以及之后的 Reader 中。

### 3.2 开放式“qualification”门没有完成判据

- **现象。** 多个“没有构造器”的门，要求的证据都没有可完成的定义，例如：
  - “actual selected future, private Tokio Cell/cfg/compiler/panic/runtime/native backing and complete caller quote must qualify together”（`docs/research/hdfs-host-owned-acquisition-verification-20261029.md`，“Closed activation”一节）；
  - “a fresh actual provider strict-driver replay … new complete source/layout/features/artifact qualification”（`third_party/krb5/README.prisena.md:37-39`）。
- **结果。** 这类门永远不会被关上，HDFS 也就永远不会进入应用：10 个 PR 已经合入，但应用层仍然零入口。
- **推荐（D-H2）**：
  - **判据。** 一个门可以开放，当且仅当：
    1. 它的输入来自构建期 pin 或运行期测得的 Layout；
    2. 单元测试证明，成功、失败、取消、panic 各路径上，账本、任务与付费都回到基线；
    3. 残余风险有书面记录，例如 Tokio 内部分配、allocator 开销、RSS 都不逐项付费。
  - **不变的部分。** 上限数值不变：16 MiB Kerberos、128 MiB Job、256 MiB 聚合、4 条 NN 通道。

### 3.3 中止的验证：对象已被替换

- **对象已不存在。** 被中止的是 MIT C 库与 JDK 对端上的一份草稿。ADR-0232 之后，应用里没有 MIT，也没有 JDK 客户端。
- **保证仍然欠着。** ADR-0224/0225 要求的“篡改、重放、乱序、降级、时间异常被拒绝”仍未提供。
- **推荐（D-H9）**：
  - 旧草稿保持原状，不检视、不重跑。
  - 对新对象——Prisena 自己的 Rust 状态机与解析器——新写一组进程内、确定性、使用虚构密钥的防御性一致性测试，再加上自有 fixture 的配置类负向用例。
  - 这既不是“恢复”，也不是“静默豁免”，符合 ADR-0232 第 97-99 行。设计见第 6 节。

### 3.4 实际保护的证据由什么构成

- **MIT 时代的做法。** 用 `gss_inquire_context` 读出实际 flags，判断 `(flags & 0x3e)==0x3e`。
- **纯 Rust 机制的现状。**
  - `mechanism.rs` 把 AP-REP 校验、acceptor subkey 的 enctype 与密钥长度、RFC 4752 只完整性的协商记录、auth-conf 选择、密封与严格序号，都实现为相位状态机与 `Failure`（`crates/prisena-hdfs-nn/src/mechanism.rs:44-83`）。
  - 没有可以“查询”的实际 flags。
- **推荐（D-H8）**：
  - 实际保护的证据，就是该状态机的后置条件，再加上第 6 节的负向测试。
  - `requested_flags` 继续标为 requested，不再要求 MIT 式的 inquire 结果。

### 3.5 每操作获取与 KDC 预算的相互作用

- **每个 Slice 都是一次完整的 Kerberos 获取。** ADR-0224 第 2 条（owner 接受）禁止跨操作缓存凭证，所以每个 Slice、每次 Check、每次 Open 都要一次 AS+TGS。
- **核心现在只许每分钟 4 个 Slice。**
  - 核心对 FreshPerOperation 来源，每个 Slice 计一次凭证获取（`workspace_browser/browser.rs:2025-2030`）。
  - 已采纳的 D8 值是每 Binding 60 s 内 4 次（`workspace_browser/policy.rs:499-509`）。
  - 结果：HDFS 显式浏览每分钟最多展开或刷新 4 个目录。
- **D8 值的初衷是防锁定。** D8 的注释写的是“Conservative account-lockout protection”。
- **HDFS 的失败可以精确分类。** KDC 返回的错误能区分：预认证失败、主体不存在、key 过期，与网络错误、时钟偏差。
- **成功的 AS 交换不计入锁定计数。**（推断：AD 与 MIT 的锁定计数只计失败的预认证。）
- **推荐（D-H5）**：
  - 成功路径放宽到每分钟 12 次（前台）。
  - 认证类失败一出现就暂停，显式重试限速到每分钟 1 次。
  - 自动获取每分钟最多 1 次。

## 4. 方案比较

| 方案 | 做法 | 优点 | 问题 | 结论 |
| --- | --- | --- | --- | --- |
| A 按原计划线性推进 | Stage C 全部（含 Reader）与 D 完成后才做 E/WP-H2 | 不改计划 | 浏览被与之无关的 Reader 工作阻塞；开放式 qualification 没有终点；WP-H2 至少晚 7 个 PR | 否决 |
| **B 推荐：C1/C2 拆分，纵向切片** | Check → 浏览 → Open → live read → SQL；每个角色在其相关 gate 满足后激活；有限判据；防御性测试替代被中止的验证 | 最短路径；安全边界不变；每步都能 native 验收 | 需要协调者采纳 D-H1…D-H16；Stage C 文档要改写 | **采纳** |
| C 用 WebHDFS/HttpFS 或网关浏览 | 先用 HTTP 网关列目录 | 实现快 | 违反 #752 owner 范围 | 否决 |
| D Root 级会话复用服务票据 | 一次获取服务多个 Slice | KDC 负载小，体验好 | 违反 ADR-0224 第 2 条（owner 接受）的“no cross-operation credential cache” | 否决；只在 owner 重开 ADR-0224 时考虑 |
| E Host 直接读 DN 来 Open | 跳过 Reader | 省掉 Reader 工作 | 违反 ADR-0228；Host 获得 DN 读取与 block token 权限；失去隔离 | 否决 |
| F 换用 hdfs-native 等现成 crate | — | — | ADR-0232 已否决 | 否决 |

## 5. 推荐路径

工作包编号为 HD-x，卡片已压缩并入[执行计划](storage-browser-execution-plan-20261029.md)第 4 节。每个包一个 Agent、一个 PR。规模：S < 0.5 天，M 约 1–1.5 天，L 约 2–3 天 Agent 时间，含评审修复轮。这是参照存储浏览器各 WP 的节奏得到的推断。

### 5.1 到 WP-H2

```mermaid
flowchart LR
  HD0[HD-0 决策与文档] --> HD1[HD-1 Host 获取启用]
  HD0 --> HD2[HD-2 NN/KDC 防御性测试]
  HD4[HD-4 NN 叶子原因拆分] --> HD5[HD-5 浏览 Runtime]
  HD1 --> HD5
  HD1 --> HD3[HD-3 Connection Check 端到端]
  WP11b[(WP11b 合入)] --> HD3
  HD3 --> HD6[HD-6 WP-H2 接线与 UI]
  HD5 --> HD6
  HD2 --> HD6
  HD8[HD-8 HDFS 验收 fixture] --> ACC2{{owner native 验收 WP-H2}}
  HD6 --> ACC2
  HD6 --> HD7[HD-7 自动校准 D3]
  HD1 -.可选.-> HD9[HD-9 有界解析]
```

| 顺序 | 包 | 产出 | 前置 | fixture | 规模 |
| --- | --- | --- | --- | --- | --- |
| 1 | HD-0 | ADR（协调者分配编号，建议 0245）采纳 D-H1…D-H16；改写 HDFS 计划的 Stage C/E 与完成状态；修订 HDFS_REMOTE_READING、HDFS_CONNECTIONS、HDFS_READER；#760 的结论 | 无 | 无 | S（只改文档） |
| 1 | HD-4 | `prisena-hdfs-nn` 区分 NotDirectory/替换、UnresolvedPath、非法子名、深度与长度超限；给出精确的 Limit 原因；有界的测试构造器；Driver 采用这些原因 | 无 | 无 | S |
| 1 | HD-2 | 进程内防御性测试：NN 的 RFC 4752 机制与 Host AS/TGS（第 6 节，T-N1/T-N2） | HD-0（政策） | 无 | M |
| 1 | HD-8 | HDFS 应用验收 fixture：发布到回环地址的端口、虚构 realm、两个主体、种子命名空间、audit/atime/RPC 观测脚本、清理；`LOCAL_ACCEPTANCE` 的 HDFS 清单 | 无 | Hadoop 3.5.0 镜像（已缓存）、MIT krb5kdc；Stage F 另需受控 DN overlay | M |
| 2 | HD-1 | 开放 `DriverTaskQualification`（D-H2）；KDC 故障转移（D-H7）；Host 层每 Binding 的 KDC 预算与认证暂停（D-H5）；失败分类；取消、panic、账本测试（T-N3）；跑 provider 的 `verify-source.py` 与原始测试 | HD-0 | 无（mock KDC/NN） | M |
| 3 | HD-3 | HDFS Connection Check：Tauri 命令（只在 opt-in 下）、typed 证明 wire、`HdfsCheckResult` UI、i18n；legacy 路径不变 | HD-1、WP11b 合入 | 开发用 mock；验收用 HD-8 | M |
| 3 | HD-5 | 生产 `Runtime`/`NameNode`（actor 任务），`hdfs_account` 浏览器预留适配器（后台 ≤1 条 NN 通道、不占最后一条），准入 getFileInfo（D-H3），核心调度器的 HDFS 获取分支（D-H5），Root generation 与 DiscoveryScope | HD-1、HD-4 | mock；另有一项 ignored 的 fixture 测试 | L |
| 4 | HD-6 | WP-H2 接线：`hdfs_source.rs`、`BrowserMountAccess` 的 HDFS 获取、Mounted Root Check（typed）、`open_mounted_root` 的 HDFS 分支、D4 重绑定、Explorer 摘要与状态、文档 | HD-3、HD-5、HD-2 | HD-8 | L |
| 5 | HD-7 | D3 自动校准：HDFS 下限、自动预算，并修复 `policy.rs:148-149` 的间隔缺陷；UI 状态 | HD-6 | HD-8 | S |
| 可选 | HD-9 | Host 有界正向解析（D-H6） | HD-1 | 无 | S |

- **WP-H2 的出口**：HD-6 合入，加上 owner 在 HD-8 fixture 上完成 native 验收（第 10 节的 B-HD1…B-HD20）。
- **HD-7**：可以和 owner 验收放在同一轮，也可以在验收之后单独验收。

### 5.2 从 WP-H2 到 WP-H3

```mermaid
flowchart LR
  HD4 --> HD10[HD-10 getLocatedFileInfo + Host 准备观察]
  HD5[HD-5] --> HD10
  HD0[HD-0] --> HD11[HD-11 DN 传输 crate + 共享 SASL 机制]
  HD10 --> HD12[HD-12 Reader producer]
  HD11 --> HD12
  HD12 --> HD13[HD-13 Host Reader 编排与 Worker 准入]
  HD13 --> HD14[HD-14 Parquet 的 Reader 后端与来源声明]
  WP12d[(WP12d 声明 schema v11)] -.先 v11，后 v12.-> HD14
  HD14 --> HD15[HD-15 WP-H3 Open As 与 Activation]
  HD6[HD-6] --> HD15
  HD15 --> HD16[HD-16 Stage F 验收包与读取侧防御性测试]
  HD16 --> ACC3{{owner native 验收 WP-H3}}
```

| 顺序 | 包 | 产出 | 前置 | fixture | 规模 |
| --- | --- | --- | --- | --- | --- |
| 1（可与 WP-H2 并行） | HD-11 | 新 crate `prisena-hdfs-dn`：DataTransferProtocol SASL（GSS）、READ_BLOCK、包解析、CRC32/CRC32C（手写表，不新增依赖）、来源指南的上限。把 RFC 4752 机制抽成 NN 与 DN 共用的模块，例如新 crate `prisena-hdfs-sasl`。带测试对端的单元测试，以及 ignored 的 fixture 读取（入库说明：卡片与执行计划统一为不拆新 crate，把 `mechanism` 在 `prisena-hdfs-nn` 中公开为窄 API 模块，例如 `prisena_hdfs_nn::sasl`，理由是改动更小） | HD-0 | 受控 DN overlay | L |
| 2 | HD-10 | NN `getLocatedFileInfo`：有界组装后交给 `prisena-hdfs-file-observation::observe`。`prisena-core` 依赖 file-observation 与 mapped-storage（工作区内 crate）。Host 的 Activation/准备观察用 `needBlockToken=false`（D-H12），冻结 witness，并按 DataNodeMapping 得到数字形式的 DN 元组（入库说明：按 [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) 第 17 条，Host 不得依赖 `prisena-hdfs-mapped-storage`；HD-10 最多新增 `prisena-core → prisena-hdfs-file-observation` 一条边，前提是该 crate 只处理元数据、不读文件内容、不 mmap，并在同一 PR 中更新 `scripts/check-host-graph.sh`、通过 `bun run format-host:check`；否则不新增边） | HD-4、HD-5 | 浏览 fixture | M |
| 3 | HD-12 | Reader producer：Hello 之后导入胶囊；ReaderFunding partition；初始 NN 观察与 Host witness 比较；按 range 读 DN；逐 range 的 NN fence；最终 fence；drain；报告 | HD-10、HD-11 | mock；ignored fixture | L |
| 4 | HD-13 | Host 编排：准备、TGS 精确服务集、spawn、Hello、供给、SCM_RIGHTS grant 给 Worker、supervise、reap、最终回执；Worker 侧 partition 构造与供给准入（替换 `job.rs:1510-1516` 的拒绝）；回执先于发布 | HD-12 | 同上 | L |
| 5 | HD-14 | Parquet `ReaderBacking` 的 range 通道变体，实现 `ParquetRandomAccess`；声明来源 `readerRange`（D-H13；入库说明：协调者改为由 HD-14 引入并把声明 schema 升到 v12，不与 WP12d 的 v11 同批）；Open Job 的预算与“observed-witness”出处标注 | HD-13 | 同上 | M |
| 6 | HD-15 | WP-H3：通用显式 Open As（不透明普通文件 Entry，含无扩展名）；协议适用性；两种选择意图映射到 Activation Observation；复用 Session 之前比较新 witness；UI | HD-6、HD-14 | 读取 fixture | M |
| 7 | HD-16 | Stage F 验收包：在屏障处注入变异（append、truncate+regrow、覆盖/重建 ABA、concat）；Reader 隔离拒绝探针（只在 test feature 下）；DN 链路防御性测试（T-N5）；`LOCAL_ACCEPTANCE` 的 Stage F 清单 | HD-15 | 读取 fixture | M |

- **WP-H3 的出口**：HD-16 合入，加上 owner 的 native 验收（B-HD30…B-HD44）。
- **之后（估计，不展开）**：
  - Stage G：把 Preview、Introspect、Page detail 与 bytes 接到同一 Reader 后端，用各自的预算类，2–3 个 M。
  - Stage H：单文件只读 SQL，执行期 fence 与最终 fence，1 个 L。
  - Stage I：发行 cohort，签名后的 bundle 与 `otool -L`，1 个 M，另有发行 gate。

### 5.3 关键路径与时间（推断）

- **WP-H2 的关键路径**：HD-0 → HD-1 → HD-5 → HD-6，HD-3 与 HD-5 并行。
  - 全部 9 个包合计 Agent 时间约 10–14 天；关键路径的墙钟约 6–8 天。
  - 前提：WP11b 先合入；不计 owner 验收的排期。
- **WP-H3 的关键路径**：HD-10（与 HD-6 并行）→ HD-12 → HD-13 → HD-14 → HD-15 → HD-16。HD-11 从第 1 天就可以开始。
  - 7 个包合计 Agent 时间约 10–15 天；WP-H2 合入之后还需墙钟约 7–10 天。
- **两条线合计**：16 个 PR，含可选的 HD-9 为 17 个；Agent 时间约 20–28 天，墙钟约 13–18 天。这些都是推断，建议在 HD-1 与 HD-5 完成后按实际节奏校准。

## 6. 安全敏感测试的设计

### 6.1 目的与定性

- **目的。** 验证 Prisena 自己的 HDFS 客户端在收到畸形或被改动的对端输入时，能拒绝、终止并清理。这是 ADR-0224 第 58 行、ADR-0225 第 37 行与 #804 要求的防御性一致性测试。
- **不做什么。** 不对任何第三方系统做测试，不制作可用于其他系统的工具，也不针对任何系统的保护机制。

### 6.2 对象

1. **Prisena 自己的代码**：
   - `prisena-hdfs-nn::mechanism`（RFC 4752 状态机）与 `transport`；
   - `prisena-hdfs-auth`（AS/TGS 结果的接纳）；
   - `hdfs_access`（Check 组合与 supervisor）；
   - 之后的 `prisena-hdfs-dn`（DN SASL 与包解析）、Reader 隔离。
2. **测试对端**：
   - 写在测试代码里的“对端替身”。服务端的 token 由 vendored krb5 的 acceptor 与 per-message token API（`third_party/krb5/src/acceptor.rs`、`token`）产生。
   - 密钥、主体和 realm 都是测试内生成的虚构值，例如 `PRISENA.TEST`、`nn/fixture.test`。
   - KRB-ERROR 用 DER 构造；vendored provider 自己的测试就这样做（`third_party/krb5/src/client.rs:3190-3200` 附近构造 `KDC_ERR_PREAUTH_FAILED`）。
3. **自有 Docker fixture**（HD-8）：只改服务端配置，不改报文。

### 6.3 范围与禁止项

- **允许**：
  - 在进程内，对测试对端产生的消息做单点改动：翻转 1 个字节、截断、重复、交换两条消息的顺序、改写声明的 enctype 或长度字段；
  - 在调用相位之外调用 API；
  - 注入 `now`。机制的 API 本来就带显式 `now: i64` 参数，例如 `mechanism.rs:232`。
  - 在 fixture 上把 NN 配成 `hadoop.rpc.protection=integrity`；KDC 不发 enctype 20；轮换 kvno；停掉 KDC；缩短票据寿命。
- **禁止**：
  - 网络拦截代理与中间人工具；
  - 对任何服务运行通用 fuzzer 或随机流量；
  - 真实凭证、真实集群、第三方主机；
  - 检视、复用、改写或“重跑”2026-10-27 被中止的 MIT 草稿；
  - 在代码、提交和 brief 中使用进攻性的措辞。用例统一命名为 `refuses_*` 或 `rejects_*`。

### 6.4 断言（每个负向用例都要检查）

1. 返回 typed 拒绝，即指定的 `Failure` 变体或失败类。
2. 相位进入 `Terminal`，之后任何调用都被拒绝。
3. 不向调用方交出任何明文或数据字节。
4. 只有一次尝试：没有重连、重试、换端点或换机制。用计数器或 mock 记录断言。
5. 付费、任务与 socket 回到基线。
6. `Debug`/`Display`、日志与 wire 中不含密钥或票据字节：先把测试密钥的十六进制串化，再在格式化输出中搜索。

在 fixture 上，另外断言 KDC 日志与 NN audit 中的尝试次数有上界。

### 6.5 用例目录

| ID | 层 | 用例（全部预期为拒绝且终止） | 证据类别 |
| --- | --- | --- | --- |
| T-N1 | NN 机制（进程内） | AP-REP 翻转字节、缺序号、标志与 subkey 实际存在性不一致、subkey 不是 20 或长度不是 32 字节；layer offer 翻转、缺 0x04 机密位（降级）、offer 被加密而不是只做完整性保护、超长、对端最大值过小；auth-conf 之后收到未密封记录、密封记录翻转、序号重放、序号跳跃、乱序、缺 acceptor 方向位（反射）、超长；在错误相位调用；`now` 超过 endtime 或早于 starttime；SPN 与配置不符；票据 enctype 不是 20；诊断中不含密钥 | 设计正确性 |
| T-N2 | Host AS/TGS（进程内，测试 `HostIo`） | KRB-ERROR PREAUTH_FAILED、C_PRINCIPAL_UNKNOWN、CLIENT_REVOKED、KEY_EXPIRED（认证类，暂停）；ETYPE_NOSUPP（策略类，请求中只列 20，不回退）；KRB_AP_ERR_SKEW（环境类）；对其他主体或 realm 的回复；跨 realm referral；回复超过 64 KiB、长度前缀截断、零长度；KDC 不回答（deadline）；在每个 await 点取消；第一个 KDC 拒绝连接时切换到第二个，而收到 KRB-ERROR 后不切换 | 设计正确性 |
| T-N3 | Check 组合（进程内） | supervisor 队列满（第 33 个被拒）；Check 期间 Revision 变化，发布被拒；vault 锁定时 KDC mock 收到 0 字节；两个身份并发，各自的 AS-REQ cname 正确；测试注入的 panic 让操作失败，任务被 join，付费按策略保留；账本回到基线 | 设计正确性 |
| T-N4 | fixture 配置（协调者执行） | NN `integrity` 下 Check 被拒（降级不被接受）；主体没有 enctype 20 时被拒；配置里 SPN 写错；轮换 kvno 后，每次显式尝试在 KDC 日志里恰好留下 1 条失败、没有自动尝试；KDC 停止后退避；短票据下 Generation 到期（可选） | 协议库证明 |
| T-N5 | DN 链路与 Reader（Stage F） | DN SASL 同 T-N1；包头超长、CRC 不符、包序号跳跃、block id 不符；ERROR_ACCESS_TOKEN 之后不换 token 重试；Reader 隔离探针（只在 test feature 下）连接 KDC 端口、DNS、canary 文件、普通 DN 端口都被拒，而 NN/DN 元组被允许；变异矩阵在屏障处注入 | 设计正确性 / 协议库证明 / 原生验收 |

**T-N1 勘误（2026-11-01，协调者独立评审后的裁定）。** 原表的“缺 subkey”
误把可选的 acceptor subkey 当作必需项。JDK 默认不发送它，先前两次 Hadoop
3.5.0 normal 运行也都观测到 `acceptorSubkeyObserved=false`，并完成了 auth-conf。
按 RFC 4121 与 ADR-0225，实际使用的保护密钥必须是 enctype 20、32 字节：
acceptor subkey 存在时使用它，否则使用 initiator subkey；存在的 acceptor
subkey 本身也必须满足 20/32，token 的 AcceptorSubkey 标志必须与其存在性一致。
因此反向用例改为标志不一致、算法或长度错误；另加无 acceptor subkey 时通过
AuthConf 和双向密封的正向对照。ADR-0245 D-H8 的相关语句按“存在时”理解，
ADR 正文不改。先前 normal 记录仍只覆盖原来的源码与制品，不覆盖本次新源码。

**AS-REP 篡改。** 构造一个合法的 AS-REP 需要可控的 nonce。如果 provider 的测试向量或现有接缝不足以在不改生产代码的前提下完成：

- 用 T-N4 的“错误 keytab，AS-REP 解密失败”在 fixture 上覆盖；
- 证据类别如实标为协议库证明；
- 不为测试改动生产代码的随机源。

### 6.6 执行与评审规程

1. **成形。** T-N1–T-N3 是普通 `cargo test` 单元测试，按表驱动编写；每个用例用文档注释写明目的，例如“ADR-0225: auth-conf 之后的未密封记录必须被拒绝”。
2. **fixture 负向。** T-N4 由协调者在 Claude 命令沙箱之外运行，容器名与端口和 FTP/SFTP harness 不同（第 8 节）；只读日志计数，不保存密钥。
3. **brief 开头的写法。** 给实现 Agent 的 brief，第一段固定写：
   > “本任务为 Prisena 自己的 HDFS 客户端增加防御性单元测试：确认它拒绝测试替身产生的畸形或被改动的输入。所有密钥都是测试内生成的虚构值；不访问任何外部主机；不使用真实凭证。”
4. **评审。** 一个 PR 只加测试或拒绝路径。评审确认：没有网络代理，没有 fuzzer，没有引用旧草稿。
5. **若再次被平台中止。** 停止，记录被中止的确切用例与措辞，不改写、不重试，交协调者裁定。可以把该用例改为只在 fixture 上做配置类验证，或者把它列为残余风险。

## 7. 安全与隐私分析

- **凭证驻留。**
  - keytab 只在 vault 与 Host 内存中；TGT 与服务票据只存在于一次 Host 操作之内。
  - 浏览期间不产生任何 DN 凭证或 block token：浏览只调用 getFileInfo/getListing，D-H12 也让 Host 观察不取 token。
  - Stage F 起，Reader 只收到精确的服务集；Format Worker 不持有任何 HDFS 凭证（ADR-0228）。
- **WebView。** 没有 keytab、路径、票据、token 或原生 cursor。Check 证明只含 enctype 编号、布尔事实、主体文本与时间；主体文本已经是非秘密的设置。
- **锁定风险。** 认证类失败会暂停该 Binding 的自动获取，显式尝试也限速到每分钟 1 次，直到成功或更换 keytab（D-H5）。T-N4 用 KDC 日志计数验证。
- **对外暴露。**
  - 每个 Slice 一次 AS-REQ：KDC 运维方能看到浏览的时间分布（推断，属于固有的元数据暴露）。
  - NN audit 记录主体的 `getfileinfo`/`listStatus`。
  - Host 解析 KDC/NN 主机名会向解析器暴露集群主机名；Reader 不做 DNS。
  - 文档如实披露这三点。
- **恶意或故障的 NN。** 批次有界预检（4096 条、8 MiB 帧、16 MiB 解码）；名字中的控制字符、`.`、`..` 被拒；symlink 与保留命名空间被拒；NN 返回的 DN 位置必须在配置的映射之内（Stage F）；不跟随重定向，不接受 HA 或 failover。
- **残余风险**（文档写明）：
  - 服务票据被签发后，在签发方到期前仍然有效，没有服务端撤销（ADR-0224）；
  - GSS 认证的是服务身份，不证明远端二进制；
  - Tokio 与 allocator 的内部分配不逐项付费（D-H2）；
  - DNS 查询不能被取消，有界的线程池只能限制并发（D-H6）。

## 8. 有界性与预算

- **沿用的契约值（不变）**：
  - **Discovery 操作**：15 s、64 批、192 次 attempt、64 MiB socket 流字节。
  - **批次与页**：每批 4096 条、帧 8 MiB、解码 16 MiB；公开页 500 条。
  - **遍历计数**：每次遍历检查 10,000 条，每目录可见 5,000 条；每 Root 1,024 个 cursor、256 个目录、20,000 条。
  - **Host 发现保留数据**：32 MiB。
  - **聚合**：256 MiB、4 条 NN 通道、8 个 DN attempt、32 个排队操作、64 个任务。
  - **Kerberos**：owner 上限 16 MiB；每操作 73 次 KDC 交换、每帧 64 KiB、connect 5 s；Check 的 deadline 15 s。
  - 出处：`contract.rs:2296-2320`、`docs/HDFS_REMOTE_READING.md:63-86`、`hdfs_access.rs:275,449-469`、`kdc.rs:123-140`。
- **新增或调整（D-H5/D-H6）**：
  - 每 Binding 的 KDC 获取预算：前台每 60 s 12 次，自动每 60 s 1 次；认证类失败之后，显式尝试每 60 s 1 次。
  - DNS：全应用固定 2 个解析线程，每次查询的 deadline 为 min(5 s, 操作剩余时间)，每个名字最多冻结 8 个地址。
  - HDFS 校准下限（HD-7）：可见目录 300 s，展开目录 900 s，不做后台类校准；权限复查 900 s；恢复从下限开始按指数退避，上限 30 min，与 ADR-0240 第 10 条同形。
- **Stage F 沿用（不变）**：
  - 每个读取 Job 128 MiB、1 条 NN 通道、2 个 DN attempt；全应用最多 4 个 Reader。
  - range ≤8 MiB，包头 256 B，checksum 加数据 256 KiB。
  - 各类操作的 deadline：Open 60 s，Preview 60 s，Query 300 s，detail 15 s。
- **fixture 资源**：
  - 容器 3 GiB 内存、2 CPU、512 个 PID、384 MiB 状态 tmpfs（沿用 `spikes/hdfs-pure-rust-client/integration-client/VERIFICATION.md:73-78`）。
  - 发布端口只绑定 `127.0.0.1`：18088/tcp 给 KDC，18020 给 NN；Stage F 另发布 19868 给 DN GSS。
  - 容器名用 `prisena-hdfs-acceptance`，避开 FTP/SFTP harness 的固定名字与端口。

## 9. 失败与恢复

| 情形 | 分类 | 自动行为 | 显式行为 | 用户可见 |
| --- | --- | --- | --- | --- |
| KDC 连不上、超时、EOF | 网络 | 按配置顺序切换 KDC（D-H7），用尽后退避 | 可以立即重试，受预算限制 | “KDC 不可用” |
| PREAUTH_FAILED、C_PRINCIPAL_UNKNOWN、CLIENT_REVOKED、KEY_EXPIRED、解密失败（密钥错误） | 认证 | Binding 进入 AuthPaused，不再自动尝试 | 每 60 s 最多 1 次 Check；更换 keytab（新 Binding）后清除 | “认证被拒：核对 keytab 与主体；重复尝试可能锁定账户” |
| KRB_AP_ERR_SKEW、ETYPE_NOSUPP、非 20 的 enctype | 环境或策略 | 暂停自动尝试 | 允许尝试，受预算限制 | 指出具体要求，例如“需要 enctype 20”或“时钟偏差” |
| NN 不提供 auth-conf、相位异常、记录校验失败 | 保护 | 当前 Generation 与通道退役，不重连（ADR-0225） | 允许显式 Check | “服务端没有提供要求的保护（auth-conf）” |
| NN `AccessControlException` | 权限 | 只暂停该 scope；900 s 预算化复查（HD-7） | 手动刷新 | “该主体无权读取此目录” |
| NotFound、路径变成文件、fileId 变化、symlink | 来源 | 按 HDFS_REMOTE_READING 第 112-118 行映射；不出现空名条目 | — | 分别显示“不存在”“已被文件替换”“目录已重建”“不跟随 symlink” |
| 超过 5,000 条或 64 批 | 上限 | 标注覆盖受限，不跨 Slice 续列（D-H4） | 手动刷新从头开始 | “只列出前 5,000 条” |
| vault 锁定 | 凭证 | 暂停 | 解锁后，被暂停的手势继续 | “凭证已锁定” |
| access 或 Mount 编辑 | D4 | 进入 Rebinding(AwaitingActivation)，不访问网络 | 下一个浏览手势激活新代次 | “配置已更改” |
| Generation 到期（B30） | 期限 | 不派发新批次，晚到的结果被拒，投影为 Partial | 新操作重新获取 | “部分结果” |
| Reader 崩溃、挂起或被杀（Stage F） | 读取 | 不发布；kill 并 reap；保留未结清的账 | 重新 Open | “读取失败，未发布结果” |

## 10. 验收场景与证据类别

前缀 `B-HD`。原设计的 B25–B30 映射为 B-HD7–B-HD12。证据类别：

- **设计**：设计正确性，指 mock 或进程内测试。
- **协议库**：协议库证明，指 fixture 或容器。
- **原生**：原生应用验收，由 owner 执行。
- **性能**：性能测试。

### 10.1 WP-H2

| ID | 场景 | 必须观察到 | 证据 |
| --- | --- | --- | --- |
| B-HD1 | native 导入 keytab 后做 Check | 证明显示 enctype 20、32 字节密钥、auth-conf、AP-REP 已校验、NN SPN；KDC 日志有 AS 与 TGS；NN audit 中没有 FS 操作 | 协议库、原生 |
| B-HD2 | Check 失败分类（T-N4 的五种配置） | 每种失败都有 typed 原因；不回退；KDC 日志中的尝试数有上界 | 设计、协议库 |
| B-HD3 | NN 链路防御性测试（T-N1） | 第 6.4 节的全部断言 | 设计 |
| B-HD4 | KDC 获取防御性测试（T-N2） | 同上 | 设计 |
| B-HD5 | 获取的生命周期（T-N3） | 取消、panic、满队列、撤销各路径上，账本与任务回到基线 | 设计 |
| B-HD6 | Mounted Root Check：目录、文件、不存在、symlink、无权限 | 分别给出 typed 结果；只调用 getFileInfo 与一批 getListing | 设计、原生 |
| B-HD7（B25） | 中英文混排名字，`dfs.ls.limit` 调小，使批边界落在混排处 | 完整列出，不被判为乱序 | 设计（已有）、原生 |
| B-HD8（B26） | 子目录 fileId 变化、路径变成文件、路径不存在、路径含 symlink | 分别映射；不出现空名条目 | 设计（已有）、原生 |
| B-HD9（B27） | 多窗口争用 4 条 NN 通道 | 前台有保留通道；Slice 不会在排队中耗尽 deadline | 设计（已有） |
| B-HD10（B28） | 自动校准中注入 KDC 超时、kvno 轮换、chmod 000 | 只有超时会退避重试；认证失败后不再自动尝试；KDC 请求数有上界 | 设计、原生（HD-7 之后） |
| B-HD11（B29） | 编辑已激活 Root 的 access | 没有手势时，KDC 日志与 NN audit 都静默；投影标注“配置已更改” | 原生 |
| B-HD12（B30） | 发现进行中 Generation 到期 | 不派发新批次；投影为 Partial | 设计（已有）；短票据 fixture 可选 |
| B-HD13 | 只浏览时的足迹 | 主体在 NN audit 中没有 `cmd=open`；种子文件的 atime 不变（`dfs.namenode.accesstime.precision=1`）；NN 的 RPC DEBUG 日志里只有 getFileInfo/getListing；DN 端口未发布，DN 日志的 DataXceiver 计数不变 | 原生、协议库 |
| B-HD14 | 超过 5,000 条的目录 | 列出前 5,000 条并标注覆盖受限；再次刷新从头开始 | 原生 |
| B-HD15 | vault 锁定与解锁；更换 keytab | 锁定后下一次操作暂停，解锁后继续；更换 keytab 后清除 AuthPaused | 原生 |
| B-HD16 | 两个身份（alice、bob）并发浏览各自的 Root | audit 中每个主体只出现在自己的 Root 上；预算互相独立 | 原生、设计 |
| B-HD17 | legacy 路径 | HDFS 仍是“已保存、不可用”；没有 Check 或浏览 | 原生 |
| B-HD18 | 展示 | system/light/dark、400×270 最小窗口、只用键盘、VoiceOver 名称 | 原生 |
| B-HD19 | 首屏延迟 | 在回环 fixture 上，1,000 条目录首页的 p50/p95（目标：p95 < 1 s，推断值待实测）；每个手势恰好一次获取 | 性能 |
| B-HD20 | KDC 预算 | 前台 60 s 内第 13 个手势排队；认证失败后显式尝试被限速；自动每分钟 ≤1 次 | 设计、原生 |

### 10.2 WP-H3（Stage F）

| ID | 场景 | 必须观察到 | 证据 |
| --- | --- | --- | --- |
| B-HD30 | Host 准备观察 | 用 `needBlockToken=false` 取得完整 content witness；Host 进程不持有 block token（类型层面）；DN 元组只来自映射 | 设计、协议库 |
| B-HD31 | DN READ_BLOCK | 跨块边界的 range 与 oracle 逐字节一致；CRC 已校验；只有 GSS 端口 | 协议库 |
| B-HD32 | DN 链路防御性测试（T-N5） | 第 6.4 节的全部断言 | 设计 |
| B-HD33 | Reader 隔离 | NN/DN 元组被允许；KDC、DNS、canary 文件、普通 DN 端口被拒 | 原生（平台） |
| B-HD34 | 供给的顺序与过期 | Hello 之前没有任何秘密；epoch 或 nonce 不符、晚到的供给都被拒 | 设计、原生 |
| B-HD35 | 最终回执 | 只有最终 NN fence 通过、Reader 已被 reap 之后才发布；range 中途杀掉 Reader 时不发布，账本回到基线 | 设计、原生 |
| B-HD36 | Format Worker 不持有凭证 | 供给与 grant 类型中没有凭证字段（wire 测试） | 设计 |
| B-HD37 | 浏览 → 打开 `.parquet` | Inspection Document 与本地 oracle 一致（6,000 行、12 个 Row Group、schema） | 原生 |
| B-HD38 | 无扩展名文件 Open As Parquet；非 Parquet 文件 Open As | 前者成功；后者由 Worker 校验 magic 后拒绝 | 原生 |
| B-HD39（B18） | 在屏障处 append、truncate+regrow、覆盖或重建（ABA）、concat | 判为来源漂移，不发布部分结果；“打开最新”建立新 Session | 协议库、原生（子集） |
| B-HD40 | 复用已保留的 Session | 聚焦已打开的 Tab 不访问网络（audit 静默）；普通激活先比较新 witness，不一致时不把旧证据标为当前 | 原生 |
| B-HD41 | Open 中取消；Worker 丢失；Host 死亡 | Reader 被 reap 或由 watchdog 退出；不发布；外部观察不到孤儿 | 原生、设计 |
| B-HD42 | 第 5 个并发读取 | 在 deadline 内排队，或按上限拒绝；聚合 256 MiB | 设计 |
| B-HD43 | footer 与 Page 上限 | 捕获预算不变；每个 range ≤8 MiB | 设计、原生 |
| B-HD44 | Open 延迟与读取量 | 与本地 oracle 比较 | 性能 |

## 11. 规模、并发与冲突

### 11.1 规模

| 段 | PR 数 | L / M / S | Agent 时间（推断） |
| --- | --- | --- | --- |
| WP-H2 | 9（含 HD-0 文档 PR），另有可选的 HD-9 | 2 L（HD-5、HD-6），4 M（HD-1/2/3/8），3 S（HD-0、HD-4、HD-7） | 约 10–14 天 |
| WP-H3 | 7 | 3 L（HD-11/12/13），4 M（HD-10/14/15/16） | 约 10–15 天 |
| 合计 | 16（含可选的 HD-9 为 17） | — | 约 20–28 天；按 2–3 个构建型 Agent 并行，墙钟约 13–18 天 |

### 11.2 并发度

- **随时可做，不依赖其他包**：HD-0（只改文档）、HD-8（脚本，Docker 由协调者排期）。
- **第一批构建型（最多 3 个）**：HD-4、HD-2、HD-11。它们只碰 HDFS crate，与浏览器其他 lane 没有共享文件。
- **之后**：HD-1 → HD-5 / HD-10，与 HD-3 并行。HD-6、HD-15 必须等对应的共享文件 owner 空出来。
- **磁盘是实际的上限。**
  - 可用 90 GiB；现有两个 worktree 的 target 各超过 100 GB。
  - 开工前先 `cargo clean` 已合入 worktree 的 target，例如 WP11b 合入之后。
  - HDFS 各线开发期间只跑 crate 范围的检查，例如 `-p prisena-hdfs-nn`、`-p prisena-core --lib`；`prisena-core` 不含执行引擎，单个 target 约 10–20 GB（推断）。全量 workspace 检查只在 PR 结尾跑一次。
  - Stage F 的包会编译 Worker 与 DataFusion，target 接近 100 GB。
  - 建议 HDFS 线共用一个 `CARGO_TARGET_DIR`，按执行计划第 6.1 节的 `pgrep`/`touch` 规程。

### 11.3 与其他 lane 共享的文件

| 文件 | HDFS 包 | 冲突方 | 处理 |
| --- | --- | --- | --- |
| `crates/prisena-core/src/connection_registry.rs` | HD-3、HD-6 | WP11b、WP-L | 等 WP11b 合入；与 WP-L 串行 |
| `src-tauri/src/connection_runtime.rs`、`remote_roots.rs`、`host.rs`、`lib.rs` | HD-3、HD-6、HD-15 | WP11b、WP12（Open 副本）、WP-L（删除旧路径） | 等 WP11b 合入；WP-L 排在 HD-6 之后，或在 HD-6 之前完成并 rebase |
| `crates/prisena-core/src/host_api.rs`、`crates/prisena-schemas/src/registry.rs`、`schemas/`、`src/generated/wire/` | HD-3、HD-6、HD-15 | WP11b、WP12 | 生成文件 rebase 后重新运行 `wire:write` |
| `workspace_browser/application/source.rs`、`application.rs`、`open.rs` | HD-6、HD-15 | WP11b（ftps_source）、WP12（Open 副本）、WP-F（默认开关） | 等 WP11b；与 WP12e、WP-F 串行 |
| `workspace_browser/policy.rs`、`scheduler.rs`、`browser.rs`、`authority.rs` | HD-5、HD-7 | WP11b（FTPS 一节）、WP-P（D8 测量修订） | 只在各自子节追加；WP-P 改数值时通知 HDFS 线 |
| `workspace_browser/contract.rs`、`wire.rs` | 可能需要 1–2 个 HDFS 披露原因（HD-6） | 所有 lane | 走 CR，由契约 owner 处理 |
| `crates/prisena-core/src/application_settings.rs`、`hdfs_settings_migration_tests.rs` | 本路径**不改**设置 | WP11b 占用 V8/V7 并修改 HDFS 迁移测试的期望 | HDFS 若以后要改，就用 local V9 / portable V8 |
| `src/components/connections/ConnectionsSidebar.tsx`、`connectionCheckNotice.ts`、`connectionsState.ts`、`src/api/*.ts`、`src/i18n/en.ts` | HD-3、HD-6 | WP11b | 等 WP11b；i18n 只在 `connections.hdfs.` 与 `storageBrowser.hdfs.` 前缀下追加 |
| `src/components/explorer/`、`src/workbench/useStorageBrowser.ts` | HD-6、HD-15 | WP12（Open 副本）、WP14（layoutHint） | 串行，或分到不同组件 |
| `crates/prisena-format-plugin-host/src/recognition.rs`、`source_authority.rs` | HD-15 | WP12、WP14 | 按执行计划第 5 节，这些文件的 HDFS 部分归 WP-H3；串行 |
| `format_worker.proto`、`crates/prisena-format-worker-runtime/src/{job.rs,source_range.rs}`、`crates/prisena-plugin-sdk/src/range_*` | HD-12、HD-13、HD-14 | WP12d（capturedCopy 私有契约） | WP12 卡片已写明“与 HDFS worktree 串行，先合入者固定哈希” |
| 插件声明 schema（`scripts/format-plugins.ts`、`plugins/formats/*/plugin.json`、生成文件） | HD-14（`readerRange`） | WP12d（v11 `capturedCopy`）、WP14 | 推荐 WP12d 的 v11 schema 同时加入枚举值 `readerRange`，只加 schema，不加任何插件声明；HD-14 再在 Parquet 中声明（D-H13）。入库说明：协调者改为由 HD-14 引入 `readerRange` 并升到 v12，排在 WP12d 的 v11 之后 |
| `plugins/formats/parquet/native/src/source.rs` | HD-14 | WP12e（Parquet 的 capturedCopy） | 串行 |
| `Cargo.toml`、`Cargo.lock` | HD-10（入库说明：按 ADR-0245 第 17 条，最多新增对 `prisena-hdfs-file-observation` 的一条边，不依赖 `prisena-hdfs-mapped-storage`）、HD-11（新的工作区 crate） | WP12 | 同一时间只有一个改 lock 的 PR |
| `docs/ARCHITECTURE.md`（HDFS 子节）、`docs/HDFS_*.md` | 全部 HD | — | HDFS 线自有 |
| `docs/LOCAL_ACCEPTANCE.md`、`PRODUCT_MAP.md`、`README.md`、`SECURITY.md`、`CHANGELOG.md`、`DESIGN_DECISION.md` | HD-0、HD-6、HD-15、HD-16 | WP11b、WP12、WP13、WP14 | 只追加；冲突时拼接 |
| ADR 编号 | HD-0 | 0241（FTPS）、0242（WP12）、0243（WP13）、0244（WP14） | 建议 HDFS 用 0245，由协调者确认（已确认：ADR-0245） |

## 12. 风险与需要实测的项

### 12.1 风险

- **R1：防御性测试再次被平台中止。**
  - 缓解：第 6 节的定性与 brief 措辞；拆成小 PR。
  - 若仍被中止：按第 6.6 节第 5 条处理，不改写重试。
- **R2：磁盘。** 两个现有 target 已占 226 GB，可用只有 90 GiB。
  - 缓解：先清理，开发期间只跑 crate 范围的检查，共用 target。
- **R3：WP11b 与 WP-L 的冲突窗口。**
  - HD-3、HD-6 必须在 WP11b 之后开工。
  - WP-L（删除旧路径）若与 HD-6 同时进行，`remote_roots.rs` 冲突最重。建议 WP-L 等 HD-6 合入。
- **R4：Stage F 的跨进程付费设计**（HD-12/HD-13）可能比预计大。
  - 缓解：D-H2 的有限判据；HD-13 可以再拆成 Host 侧和 Worker 侧两个 PR。
- **R5：fixture 不可完全复现。** 镜像里的 apt 输入是浮动的（#771），只能按摘要固定。可以作为证据，但不能作为发行制品。
- **R6：每分钟 12 次的前台预算在企业 KDC 上的表现未知。**
  - 缓解：认证类失败立即暂停，并限速。
  - 若 native 验收中遇到 KDC 侧告警，退回每分钟 4 次（D-H5 已列出这一备选）。
- **R7：#826 的受控 DN 重启与滚动升级未资格化。**
  - 不阻塞自有 fixture 上的 Stage F 验收（D-H14）。
  - 产品文档必须写明这一前提。

### 12.2 需要实测的项（由协调者安排）

1. **端口发布。** Docker Desktop 能否把 KDC 的 TCP 端口和 NN 的 RPC 端口发布到 macOS 的 `127.0.0.1`。
   - 宿主机与容器的时钟偏差要在 Kerberos 默认的 5 min 之内。
   - macOS 原生客户端经发布端口完成 AS/TGS 与 NN GSS 握手。
2. **RPC 方法日志。** Hadoop 3.5.0 NN 的 RPC DEBUG 日志能否给出方法名。候选 logger 为 `org.apache.hadoop.ipc.ProtobufRpcEngine2`，日志行形如“Served: <method>”（推断，需要在 fixture 上确认）。用于 B-HD13。
3. **audit 能否区分调用。** NN audit 对 getFileInfo 与 getLocatedFileInfo 是否都记为 `cmd=getfileinfo`（推断：是）。如果无法区分，B-HD13 依靠 RPC DEBUG 日志与源码层面的结构保证。
4. **atime 检测。** 在 `dfs.namenode.accesstime.precision=1` 下，open（getBlockLocations）会更新 atime，getListing 不会。用于证明检测有效。
5. **首屏延迟（B-HD19）与 KDC 负载。** 在回环 fixture 上测每个 Slice 的 AS+TGS+握手+两次 RPC 耗时，以及每分钟获取次数。
6. **target 体积。** HDFS 线在 crate 范围检查下的实际 target 体积，作为并发上限的依据。

## 13. 来源

- **owner 指示与 issue**：#752（10-26 范围；10-28 纯 Rust 与“逐步创建PR合入”）、#912（10-29 D1–D8；10-31“全都排上……”与 native 验收仍由 owner 执行）、#804（10-27T04:04 中止记录）、#760、#788、#813、#814、#826、#850。
- **决策**：`docs/decisions/0224-*.md:25-60`、`0225-*.md:14-39`、`0227-*.md:12-25`、`0228-*.md:15-29`、`0232-*.md:23-99`、`0240-*.md:41-139`（SFTP 对照）。
- **契约**：
  - `docs/HDFS_IMPLEMENTATION_PLAN.md:341-379,426,568-579`
  - `docs/HDFS_CONNECTIONS.md:148-172`
  - `docs/HDFS_REMOTE_READING.md:41-118`
  - `docs/HDFS_READER.md:14-71,106-167`
  - `docs/ARCHITECTURE.md:2259-2414`
- **研究**：
  - `docs/research/hdfs-foundation-formal-integration-20261029.md`
  - `hdfs-host-owned-acquisition-verification-20261029.md`
  - `hdfs-reader-foundation-verification-20261029.md`
  - `storage-browser-complete-design-20261029.md`（第 5、11、16 节）
  - `storage-browser-execution-plan-20261029.md`（WP-H 卡、第 5–7 节）
- **代码**：正文各处的 `文件:行` 引用；Docker 与镜像数据来自本机 `docker image ls`、`du` 与 `df`（2026-10-31）。
- **外部（Hadoop 3.5.0）**：`INode.compareTo` 与 `DFSUtilClient.compareBytes`（有符号序）、`FSNamesystem.getListing`（单批持读锁）、`FSDirStatAndListingOp`（特殊返回），均已在 `docs/HDFS_REMOTE_READING.md:92,108,110` 中引用。
- **RFC**：RFC 4752（SASL GSSAPI）、RFC 4121（per-message token）、RFC 8009（enctype 20）。
