# 通用存储浏览器：并行执行计划

日期：2026-10-29。

**状态：owner 于 2026-10-29 接受本计划开始执行，并对决策门 D1–D8 一次性选择“全部按推荐”（见第 2 节的 2026-10-29 结论）；D9–D11 与 HDFS 轨道的开放政策于 2026-10-31 按 owner 授权委托，由协调者按推荐决定（ADR-0242、ADR-0243、ADR-0244、ADR-0245，见第 2 节补充（二）），尚未实现。** 本文不是 ADR、已实现能力或 native 验收；不授权任何依赖采用、凭证来源、网络权限、远程部署或 HDFS 政策变更，这些仍由各自的 ADR、依赖采用 PR 和 HDFS 轨道决定。决策门未通过的工作包不得开工。

- **设计依据**：[完整设计](storage-browser-complete-design-20261029.md)（含第二轮修订）、[第二轮复审](storage-browser-opus-hdfs-alignment-review-20261029.md)、[评审记录](storage-browser-review-record-20261029.md)。
- **代码基线**：main `eca77401`。撰写期间 main 从 `a499f5eb` 前进到这里；浏览器核心代码没有变化，HDFS 的协议化设置、路径编辑和 native keytab 输入已经实现。
- **HDFS**：HDFS 的凭证、保护、source kernel、读取和 Connection 工作仍按 [HDFS 实现计划](../HDFS_IMPLEMENTATION_PLAN.md)推进，并按 [ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md) 在独立 worktree 中接入应用。本文只安排浏览器与 HDFS 的接点，不重排 HDFS 自己的 Stage A–I。WP-H 系列须与该 worktree 的负责人协调，不在两处同时修改同一文件。2026-10-31 起，[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) 把 Stage C 拆为 Host 侧的 C1 与 Reader 侧的 C2，WP-H2/WP-H3 拆成 HD-0 至 HD-16，排进波次 4 的 E 线（第 3.1、4 节）；各 Stage 的定义与完成状态仍归 HDFS 实现计划。

- **2026-11-03 执行补充**：[原生 fixture 执行判定](storage-browser-native-cohort-decision-20261103.md)允许本次 HD-6 浏览足迹验收使用满足全部观测条件的既有 `read` cohort，并始终显式标为 `read`；不冒称 exact browse，不替代 HD-8 自身的 browse 验证、其他 C1 门或 Reader 隔离验收，不改变已接受 ADR 或应用权限。

## 0. 使用方式

- **领取**：每个执行 Agent 领一个工作包（WP），只改该 WP 拥有的路径（第 5 节）。
- **开工前必读**：AGENTS.md、本文第 5–6 节、本 WP 的卡片，以及卡片列出的完整设计章节。
- **状态跟踪**：放在 GitHub 的 [Storage Browser 实施 map](https://github.com/prisena/prisena/issues/912)（#912）上；需要单独讨论的 WP 再开子 issue。不要让多个 Agent 同时编辑本文；本文由协调者统一修改。
- **提交**：一个 WP 一个 PR，按第 6 节流程评审与合并。
- **证据类别**：每项验收都要标明属于哪一类，四类不能互相替代——设计正确性（仿真/性质测试）、协议库证明（容器服务端或 fixture）、原生应用验收、性能测试。Browser Mock 只证明展示。

## 1. 范围矩阵

| 来源 | 浏览（列举、身份、分页） | 自动同步 | 识别 | Open / 读取 |
| --- | --- | --- | --- | --- |
| Local | 交付：WP4、WP7 | 交付：FSEvents 提示 + 校准（WP8） | 沿用声明驱动识别，改用共享 RootHandle（WP7） | 沿用现有 FD witness 路径；共享 RootHandle（WP7） |
| S3 通用桶 | 交付：WP5、WP7 | 交付：按窗口预算化刷新（WP9；lease 语义见 D2） | 沿用扩展名；WP14 布局提示（[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)：零请求，不是识别候选，不提供 Open） | 沿用现有条件读 |
| S3 目录桶 / 兼容端点 | 目录桶 v1 为 NotQualified；兼容端点一致性默认 Unknown | 同 S3，按端点资格 | 同 S3；目录桶浏览为 NotQualified，没有布局提示 | 沿用；兼容端点的 If-Match 逐端点资格化 |
| HDFS | Connection 设置、路径编辑、keytab 输入已实现（#871、#877）；浏览由 HDFS 轨道完成：WP-H0b、WP-H1 已合入，WP-H2 = HD-1…HD-6（前置 HD-0、HD-8），只在 opt-in 路径上，依赖 Stage C1 与 Stage E（[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) D-H1、D-H11）；v1 每个 Slice 一个目录，不跨 Slice 续列（D-H4） | 门控：D3 | 扩展名提示 + 显式 Open As（HDFS Stage F） | WP-H3 = HD-10…HD-16（Stage F，含 Reader 侧的 C2）：经 Host 监管的 Reader 打开单个 Parquet 文件，Parquet 在 HD-14 声明 `readerRange`（声明 schema v12，D-H13）；Preview、SQL 属于 Stage G–H，不在本计划内 |
| SFTP over SSH | D6 通过后交付只读浏览试点：WP10a、WP10b | 预算化校准，随 WP10b | 扩展名；WP14 布局提示（ADR-0244） | WP12 捕获副本（[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)：Host 顺序捕获单个普通文件，≤512 MiB，v1 只有 Parquet）；SFTP 实时读取延后 |
| FTP / FTPS | D7 通过后交付只读浏览试点：WP11a、WP11b | 预算化校准，采用 ServerReported 镜像语义 | 扩展名；WP14 布局提示（ADR-0244） | WP12 捕获副本（ADR-0242）；FTPS 不提供实时读取（不资格化） |
| 其他（SMB、WebDAV、其他对象存储） | 按第 8 节模板另立工作包 | 同左 | 同左 | 同左 |

**不在本计划范围内**：
- 远程写入、复制或双向同步。WP12 的捕获副本是 Session 范围的只读临时副本，不是用户管理的下载或同步；目录或表的下载副本按 ADR-0244 不采纳；
- 远程表 Open（ADR-0244；属于各表格式计划自己的范围变化）；
- Catalog 接入：按 [ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md) 不采纳；未来的 Catalog 须另立 ADR，并满足 ADR-0244 的 Catalog 准入条件 C1–C6；
- 超大目录的索引（D9）：按 [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) 延后，按阶梯分门槛。触发条件：T1 需求、T2 更便宜的手段（WP13-A、WP13-B）不够、T3 可行、T4 就绪（新路径已是默认、目标来源已通过 native 验收、D8 已按 WP-P 复核）、T5 内存配额不够。门槛：WP13-A、WP13-B 需要 T1 与 T4；WP13-C 需要 T1–T4；WP13-D 需要 T5、已有 WP13-C 与新 ADR。parity 例外只适用于 WP13-A、WP13-C（第 2 节补充（二））；
- SFTP 的实时 range 读取：延后（[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) 的 R4：实测需求、owner 批准的读取连接政策或尝试预算、已资格化的 range 通道，三者同时成立时另立 ADR）；
- FTPS 的实时 range 读取：不提供资格（ADR-0242）；
- HDFS 自身的凭证、保护、source kernel、Reader 角色和读取的定义与完成状态，仍归 HDFS 实现计划（Stage A–I）。第 4 节的 HD 卡只按 ADR-0245 排期 WP-H2、WP-H3 所需的部分（Stage C1/C2、E、F）；Stage G–I 只有估计，不排卡。

## 2. 决策门

| ID | 决策内容 | 推荐默认 | 决定者 | 阻塞 |
| --- | --- | --- | --- | --- |
| D1 | 采纳 StorageBrowser 观察契约并写 ADR。契约包括：跨 WebView 的观察命令与事件、观察与操作分离、resident/pinned 身份、Coverage/EndEvidence/CompletenessBasis、三段式授权 | 采纳；ADR 由 WP0 起草 | 项目 owner | WP0 合入 |
| D2 | S3 后台校准是否每轮重新获取 AccessLease。这是行为变化：vault 锁定后后台会暂停 | 每轮获取；若保持现状，Status 中须披露“使用挂载时的凭证代次” | 项目 owner | WP9 启用（WP5 实现两种获取方式的策略开关） |
| D3 | HDFS：激活观察是否授权预算化的周期性新发现操作，以及 KDC/NN 失败的分类 | 按完整设计第 5 节的推荐规则；数值、每 Binding 的 KDC 预算与认证暂停见 [ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) D-H5（HD-7 启用） | HDFS owner | WP-H2 的自动同步部分 |
| D4 | access/Mount 编辑之后，Rebinding 的激活规则 | 进入 AwaitingActivation，下一个浏览手势才激活；S3 与 HDFS 一致 | 项目 owner + HDFS owner | WP7 的 registry 协调部分 |
| D5 | FSEvents 绑定方式：手写最小 CoreServices FFI，或引入 crate | 手写最小 FFI（不新增依赖，也不需要 inventory 工作）；若选 crate，按依赖政策评审 | 项目 owner | WP4 的 watcher 部分 |
| D6 | SFTP：认证方式、host key 信任模型、Rust 库选型、Connection 变体 | 认证只支持 vault-static 的私钥（可带口令）和密码，不用 agent 或 ambient config；首次信任须显式确认指纹，之后的变化停止连接并要求核对；库由 WP10a 原型比较后提出 | 项目 owner | WP10a 的依赖采用；WP10b |
| D7 | FTP/FTPS：显式/隐式 TLS、PROT P、是否允许明文与降级、数据通道会话复用、库选型 | 凭证只经已验证的 TLS 发送；不提供降级；明文 FTP 只允许匿名浏览，或者不支持；库由 WP11a 比较后提出 | 项目 owner | WP11a 的依赖采用；WP11b |
| D8 | BrowserPolicy 数值：窗口、resident、pin、Slice、IPC、隔离上限、校准周期 | 由 WP1、WP4、WP5 的原型测量后决定；HDFS 的数值直接沿用 HDFS 契约 | 项目 owner | WP8、WP9 的验收 |
| D9 | 有界磁盘索引的隐私、容量与清理政策 | 已决（[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)）：v1 不做索引，只保留驻留窗口；触发后按阶梯实施，每级有自己的门槛：有序源按需前向（WP13-A）与流式查询（WP13-B）需要 T1 与 T4；内存索引（WP13-C）需要 T1–T4；磁盘溢出（WP13-D）需要 T5、已有 WP13-C 与新 ADR；另加 parity 规则（见补充（二）） | 2026-10-31 owner 授权委托，按协调者推荐决定 | WP13-A–D（触发后）；parity 倒退时 WP13-A/WP13-C 成为 WP-F 的前置候选 |
| D10 | SFTP/FTP 读取 profile 与凭证委托：是否需要类似 HDFS Reader 的独立角色 | 已决（[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)）：只做显式“捕获副本”profile，由 Host 顺序捕获，不新增 Reader 角色；FTPS 不提供实时 range 读取，SFTP 实时读取延后 | 2026-10-31 owner 授权委托，按协调者推荐决定 | WP12 |
| D11 | 远程湖仓 marker 与 Catalog | 已决（[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)）：零请求的被动布局提示；不做远程表 Open、远程 marker 探测、目录或表的副本，也不做 Catalog；Catalog 的准入条件为 C1–C6；与 [Delta/Iceberg table plan](../TABLE_FORMAT_PLUGIN_PLAN.md) 的范围不冲突 | 2026-10-31 owner 授权委托，按协调者推荐决定 | WP14 |

**决策未定时的默认行为**：
- D2 未决：WP9 保留现有 S3 lease 语义，并在 Status 中披露。
- D3 未决：HDFS 只做显式操作加手动刷新。
- D4 未决：编辑后的 Root 进入 AwaitingActivation。

**2026-10-29 结论**：owner 选择 D1–D8 全部按上表的“推荐默认”执行。这是一次性选择，每项只看过一行摘要，没有逐项讨论，owner 可以更正。
- D1：采纳；WP0 起草的 ADR 合入时为 Accepted。
- D2：S3 后台校准每个有限操作重新获取 AccessLease；WP9 启用时同步更新 S3 与 Credential Vault 文档。
- D3：按完整设计第 5 节的推荐规则；HDFS owner 即项目 owner。
- D4：编辑后进入 AwaitingActivation，下一个浏览手势才激活；S3 与 HDFS 一致。
- D5：手写最小 CoreServices FFI，不新增依赖。
- D6、D7：采纳推荐的认证、信任与“不提供降级”规则；具体 Rust 库由 WP10a、WP11a 原型比较后交 owner 选定，选定之前不提交依赖采用。
- D8：数值由 WP1、WP4、WP5 的原型测量后提出，随实现提交并交 owner 复核；HDFS 数值沿用 HDFS 契约。
- 合并：owner 授权协调者在本地全部检查和一轮独立评审通过后，按依赖顺序 squash-merge（第 6.4 节）。

**2026-10-30 补充**：
- 协议层不采用 rclone。执行中途评估过以 rclone 替代协议 Driver；owner 决定继续自研 Local、S3、HDFS、SFTP、FTPS 的 Driver，理由是 Prisena 定位为存储工具，各协议的交互细节（SFTP 主机密钥、FTPS 证书与服务端截断、S3 兼容端点差异、HDFS Kerberos/保护）需要如实展示。WP10b/WP11b 的连接与信任 UI 展示各协议的具体事实，不做通用表单（[#912](https://github.com/prisena/prisena/issues/912)）。
- D8 的首版提议值随 CR-1（[ADR-0238](../decisions/0238-revise-storage-browser-contract-v2.md#d8-proposed-browserpolicy-v1)）提交，状态仍为“提议值，待 owner 复核”；owner 授权评审修复轮通过全量检查后直接合并，不等数值预审。

**2026-10-31 补充**：
- Codex 用量已用完，之后的实现与修复轮改由 Claude 子代理执行；评审与合并流程不变。
- **Local 首屏与 watcher 启动（协调者裁定，WP8）。** 完整设计第 8 节“先启动 watcher，再扫描”的不变量只约束**跟踪基线**，不约束首屏。原因：在 Claude 命令沙箱之外测得 `FSEventStreamStart` 是与 fseventsd 的同步 IPC，单次 0.2–1 s，并行负载下可达 2 s。WP8 把它放在首次扫描之前，使新路径 Local 首屏从 WP7 的 7 ms 变成约 200 ms 至 1 s 以上。现在的做法：
  - 首次扫描立即进行，结果作为普通观察发布；
  - watcher 与首次扫描并行启动；
  - `FSEventStreamStart` 返回 true 之后，以 `CheckpointExpired` 标记已观察子树，由有界的后续 Pass 取得 watcher 启动之后的基线；
  - 在此之前，状态显示 CatchingUp，不声称跟踪；
  - 启动失败与网卷沿用 CR-3。

  测量与测试记录在 `docs/ARCHITECTURE.md` 的 WP8 子节。

**2026-10-31 补充（二）**：
- owner 在 [#912](https://github.com/prisena/prisena/issues/912) 上的原话：“全都排上，全都按你推荐的方式设计，有些任务可以并发去实行，直到做完”。
- 协调者的解释：
  - 原先“待 owner 复核”的推荐默认与全部 D8 数值按推荐采纳。WP-P 的测量可以修正数值，修正时统一修改标注；已接受 ADR 的正文不改。
  - D9、D10、D11 与 HDFS 轨道的开放政策由协调者按推荐决定，每项写 ADR：
    - D10：[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)。只做显式“捕获副本”profile，不新增 Reader 角色；FTPS 不提供实时 range 读取，SFTP 实时读取延后。
    - D9：[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)。暂不做索引，按触发条件逐级实施：WP13-A、WP13-B 需要 T1 与 T4（T2 不适用于它们，因为它们就是“更便宜的手段”）；WP13-C 需要 T1–T4，其中 T2 指 A、B 不够；WP13-D 需要 T5、已有 WP13-C 与新 ADR。协调者另加一条 parity 规则：如果 WP-P 测出新路径在任何来源上可达的条目少于旧路径，或者排序不如旧路径，就视为 T1 已满足，T4 中“WP-F 已合并”一项不再要求；这一点只适用于 WP13-A、WP13-C，它们的其余门槛照常。此时 WP13-A/WP13-C 成为 WP-F 的前置候选，差距必须在 WP-F 之前补齐，或者明确接受。
    - D11：[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)。采纳零请求的被动布局提示；不做远程表 Open、副本和 Catalog；Catalog 的准入条件为 C1–C6。
    - HDFS 轨道：[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)。D-H1 至 D-H16 按推荐采纳，只改一处（D-H13）：插件声明的新来源 `readerRange` 不与 WP12d 的 schema v11 同批加入，改由 HD-14 引入，声明 schema 升到 v12。owner 亲自接受的 ADR-0224/0230/0231/0232 与 #752 的范围不可推翻；ADR-0245 只在委托范围内细化执行判据。评审后协调者另加第 17 条：Host 不得依赖 `prisena-hdfs-mapped-storage`，HD-10 最多新增 `prisena-core → prisena-hdfs-file-observation` 一条边，并须在同一 PR 中更新 `scripts/check-host-graph.sh`、通过 `bun run format-host:check`。issue 的整理（D-H10）由协调者在合并后执行，清单见第 4 节的 HDFS 轨道总览。
  - WP-F 的门槛只要求 Local/S3 的 parity 与 native 验收（WP3、WP7、WP8、WP9）、WP-P 的证据和 D8；WP10b、WP11b 的验收不是 WP-F 的门槛。为了不悄悄推翻 owner 亲自接受的“SFTP/FTPS 只在 opt-in 路径上提供”（ADR-0240 第 8 项、ADR-0241 第 9 项）：WP-F 切换默认路径时，SFTP/FTPS 在默认路径上仍不开放，保持现有的拒绝行为，或者放在单独的显式开关之后，直到各自的 native 验收（WP-A0 中 WP10b、WP11b 的块）通过。WP-F 实现时写一份短 ADR 记录这次默认路径变化，并给 ADR-0240、ADR-0241 加状态前言。
  - native 验收是证据，不是决定，仍由 owner 执行。
- 排期见第 3.1 节的波次 4，卡片见第 4 节。

## 3. 并行模型

### 3.1 波次

| 波次 | 可同时运行的工作包 | 进入条件 | 退出检查点 |
| --- | --- | --- | --- |
| 0 | WP0、WP3、WP-H0、WP-H0b（4 个 Agent）；owner 同时处理 D1–D7 | 无 | CP0 |
| 1 | WP1、WP2、WP4、WP5、WP6、WP-H1（6 个 Agent）；D6/D7 已通过时可加 WP10a、WP11a | WP0 已合入 | CP1 |
| 2 | WP7（1 个 Agent，关键路径）；WP10a、WP11a 若尚未开始可在此并行 | WP2、WP3、WP4、WP5、WP6 已合入；WP7 另需 D4 | WP7 合入 |
| 2b | WP8、WP9（2 个 Agent） | WP7 已合入；WP9 另需 D2；两者验收需 D8 | CP2 |
| 3 | WP10b → WP11b（Connections owner 串行；已合入 #936、#937）。WP-H2 → WP-H3 已按 ADR-0245 移入波次 4 的 E 线 | WP10b/11b：WP7 与对应的 a 段 | CP3 |
| 4 | 五条线：A 默认切换线、B WP12、C WP13、D WP14、E HDFS 轨道（见下表）；构建型 Agent 同时最多约 3 个 | 2026-10-31 补充（二）；D9–D11 已决；WP7–WP11b 已合入 | CP4、CP5；各线自己的检查点 |

**关键路径**：WP0 → WP2 → WP7 → WP8/WP9。最大并行度出现在波次 1：6 个 Agent；若 D6/D7 已决，则为 8 个。

**波次 4（2026-10-31 起）**：

| 线 | 内容（按依赖顺序） | 进入条件 | 退出 |
| --- | --- | --- | --- |
| A 默认切换线 | WP-P（进行中）与 owner 验收包 WP-A0（进行中）→ owner 执行 Local/S3 块（WP3、WP7、WP8、WP9）→ WP-F → owner 在默认路径上验收 → WP-L。SFTP/FTPS 块（WP10b、WP11b）另行执行，不是 WP-F 的门槛；通过之前，SFTP/FTPS 在默认路径上不开放 | WP7–WP11b 已合入（#932–#937） | CP4（WP-F）、CP5（WP-L） |
| B WP12 | WP12-0 → a0、d → a、b → c、e、f0 → f → g → h | ADR-0242；WP12c 另需 WP11b 已合入（已满足） | WP12 的 CP-R4（owner 原生验收） |
| C WP13 | 现在：WP13-0、WP13-M（随 WP-P 与 WP-A0）、可选 WP13-U；触发后：WP13-A–D | ADR-0243；触发组须有协调者在 #912 记录的 go；门槛逐级不同（A、B：T1 与 T4；C：T1–T4；D：T5），parity 规则只适用于 A、C | 每个判定节点在 #912 的 go/no-go 记录 |
| D WP14 | WP14-0 → WP14-1（CR）→ WP14-2 与 WP14-3 并行 → WP14-4 | ADR-0244；WP11b 已合入 | WP14-4 的 owner 原生验收 |
| E HDFS 轨道 | HD-0 → WP-H2 = HD-1…HD-6（HD-2、HD-4、HD-8 可先行；HD-9 可选）→ HD-7；WP-H3 = HD-10…HD-16（HD-11 可与 WP-H2 并行） | ADR-0245；WP-H2 只依赖 Stage C1 与 Stage E，WP-H3 依赖 Stage F（含 C2）；HD-3、HD-6 另需 WP11b 已合入（已满足） | CP-H2（WP-H2 native 验收）、CP-H3（Stage F native 验收） |

- **并发上限**：同时运行的构建型 Agent（改代码并跑构建与测试的）最多约 3 个，五条线合计。文档型工作与 owner 的 native 验收不占名额。容器 harness 同一时间只给一个 Agent 用，时段由协调者排他安排；HDFS 验收 fixture（容器 `prisena-hdfs-acceptance`）的 Docker 时段同样由协调者排期。磁盘也是实际上限：2026-10-31 可用约 90 GiB，一个全量 Cargo target 约 100 GB。开工前清理已合入 worktree 的 target；HDFS 线开发期间只跑 crate 范围的检查，PR 结尾跑一次全量，各 HD 卡共用一个 `CARGO_TARGET_DIR`（按第 6.1 节的规程）。
- **名额分配**：A 线的 WP-P 正在进行；B 线的关键路径是 a0 → b → f → g；D 线的 WP14-2 与 WP14-3 可以并行；C 线的触发组在 #912 记录 go 之前不占名额；E 线的第一批构建型卡片是 HD-4、HD-2、HD-11，只碰 HDFS crate。
- **关键路径（波次 4）**：WP-P 与 owner 的 Local/S3 native 验收 → WP-F → WP-L。parity 倒退时，协调者选定的 WP13-A 或 WP13-C 插在 WP-F 之前。

### 3.2 依赖图

```mermaid
flowchart LR
  WP0[WP0 契约冻结] --> WP1[WP1 仿真]
  WP0 --> WP2[WP2 观察核心]
  WP1 -. harness API .-> WP2
  WP0 --> WP4[WP4 Local Driver]
  WP0 --> WP5[WP5 S3 Driver]
  WP0 --> WP6[WP6 前端投影]
  WPH0[WP-H0 HDFS 文档对齐] --> WPH1[WP-H1 HDFS Driver]
  WPH0b[WP-H0b HDFS 比较器修复] --> WPH1
  WP0 --> WPH1
  WP3[WP3 锁序修复] --> WP7[WP7 集成与迁移]
  WP2 --> WP7
  WP4 --> WP7
  WP5 --> WP7
  WP6 --> WP7
  WP7 --> WP8[WP8 Local 自动同步]
  WP7 --> WP9[WP9 S3 窗口刷新]
  WP0 --> WP10a[WP10a SFTP Driver]
  WP0 --> WP11a[WP11a FTP Driver]
  WP1 -. harness API .-> WP10a
  WP1 -. harness API .-> WP11a
  WP10a --> WP10b[WP10b SFTP 连接与 UI]
  WP11a --> WP11b[WP11b FTP 连接与 UI]
  WP7 --> WP10b
  WP7 --> WP11b
  WP10b --> WP11b
  WPH1 --> WPH2[WP-H2 HDFS 浏览启用]
  WP7 --> WPH2
  WPH2 --> WPH3[WP-H3 Activation 衔接]
  subgraph LA [A 默认切换线]
    WPP[WP-P 性能与 parity 证据]
    WPA0[WP-A0 owner 验收包]
    WPF[WP-F 默认切换]
    WPL[WP-L 删除旧路径]
  end
  WP8 --> WPP
  WP9 --> WPP
  WP11b --> WPP
  WP3 --> WPA0
  WP8 --> WPA0
  WP9 --> WPA0
  WP11b --> WPA0
  WPP --> WPF
  WPA0 -- Local 与 S3 块 --> WPF
  WPF --> WPL
  subgraph LB [B WP12]
    WP12x0[WP12-0 ADR-0242] --> WP12a0[WP12a0 捕获 trait]
    WP12a0 --> WP12a[WP12a 捕获内核]
    WP12a0 --> WP12b[WP12b SFTP 捕获]
    WP12a0 --> WP12c[WP12c FTPS 捕获]
    WP12x0 --> WP12d[WP12d capturedCopy 来源形态]
    WP12d --> WP12e[WP12e Parquet 副本标签]
    WP12x0 --> WP12f0[WP12f0 WebView wire]
    WP12a --> WP12f[WP12f Host Open Copy]
    WP12d --> WP12f
    WP12b --> WP12f
    WP12f0 --> WP12f
    WP12c -. FTPS 后接 .-> WP12f
    WP12f0 --> WP12g[WP12g Explorer 与 Tab]
    WP12e --> WP12g
    WP12f --> WP12g
    WP12c --> WP12h[WP12h 文档与验收包]
    WP12g --> WP12h
  end
  WP11b --> WP12c
  subgraph LC [C WP13]
    WP13x0[WP13-0 范围落地与回归测试]
    WP13M[WP13-M 触发数据]
    WP13G[D9 触发判定：A 与 B 需 T1、T4，C 需 T1–T4]
    WP13A[WP13-A 有序源按需前向]
    WP13B[WP13-B 流式查询]
    WP13C[WP13-C 内存索引]
    WP13D[WP13-D 磁盘溢出]
    WP13M --> WP13G
    WP13G -. go .-> WP13A
    WP13G -. go .-> WP13B
    WP13G -. go .-> WP13C
    WP13C -. T5 与新 ADR .-> WP13D
  end
  WPP --> WP13M
  WPA0 --> WP13M
  WP13A -. 仅 parity 倒退时 .-> WPF
  WP13C -. 仅 parity 倒退时 .-> WPF
  subgraph LD [D WP14]
    WP14x0[WP14-0 ADR-0244] --> WP14x1[WP14-1 CR layoutHint]
    WP14x1 --> WP14x2[WP14-2 native 布局提示]
    WP14x1 --> WP14x3[WP14-3 Explorer 呈现]
    WP14x2 --> WP14x4[WP14-4 验收包]
    WP14x3 --> WP14x4
  end
  WP11b --> WP14x1
  subgraph LE [E HDFS 轨道]
    HD0[HD-0 ADR-0245 与文档]
    HD1[HD-1 Host 获取启用]
    HD2[HD-2 NN 与 KDC 防御性测试]
    HD3[HD-3 Connection Check]
    HD4[HD-4 NN 叶子原因拆分]
    HD5[HD-5 浏览 Runtime]
    HD6[HD-6 WP-H2 接线与 UI]
    HD7[HD-7 HDFS 自动校准]
    HD8[HD-8 验收 fixture]
    HD9[HD-9 有界主机名解析，可选]
    HD10[HD-10 getLocatedFileInfo 与 Host 准备观察]
    HD11[HD-11 DN 传输 crate]
    HD12[HD-12 Reader producer]
    HD13[HD-13 Host Reader 编排与 Worker 准入]
    HD14[HD-14 Parquet Reader 后端，readerRange，schema v12]
    HD15[HD-15 Open As 与 Activation]
    HD16[HD-16 Stage F 验收包]
    HD0 --> HD1
    HD0 --> HD2
    HD0 --> HD11
    HD1 --> HD3
    HD1 --> HD5
    HD4 --> HD5
    HD1 -. 可选 .-> HD9
    HD2 --> HD6
    HD3 --> HD6
    HD5 --> HD6
    HD6 --> HD7
    HD4 --> HD10
    HD5 --> HD10
    HD10 --> HD12
    HD11 --> HD12
    HD12 --> HD13
    HD13 --> HD14
    HD6 --> HD15
    HD14 --> HD15
    HD15 --> HD16
  end
  WP11b --> HD3
  WP11b --> HD6
  WPH1 --> HD5
  HD6 --> WPH2
  HD16 --> WPH3
  HD8 -. fixture .-> WPH2
  HD8 -. fixture .-> WPH3
  WP12d -. 先 v11，后 v12 .-> HD14
```

虚线：波次 0–3 中表示只依赖先行合入的 harness API，不必等对方整个工作包完成；波次 4 中表示有条件或非阻塞的关系（触发判定、parity 例外、FTPS 后接、T5、可选卡、验收 fixture、声明 schema 的先后），边上写明条件。WP-H2 在 HD-6 合入并完成 owner native 验收时完成，WP-H3 在 HD-16 合入并完成 owner native 验收时完成。WP13-A–D 的 go 由协调者在 #912 记录。

## 4. 工作包卡片

规模只是相对估计：S 小、M 中、L 大。“拥有路径”指本 WP 期间只有它能改；第 5 节给出完整的所有权表。

### WP0 契约冻结（波次 0；关键路径；M）

- **目标**：冻结 StorageBrowser 的对外 wire 契约和内部 Driver 接口，让后续工作包可以并行开发。不改变任何现有行为。
- **依赖**：无。合入需要 D1 接受 ADR。
- **拥有路径**：
  - 新目录 `crates/prisena-core/src/workspace_browser/`：`mod.rs`、`contract.rs`。`contract.rs` 包含：Driver trait、SourceTraits（顺序/比较器、seek、页一致性、完成信号、probe 语义、对象身份、提示源）、OperationSlice、DispatchTicket、EndEvidence、CompletenessBasis、错误分类，以及 BrowserPolicy 的结构与版本号（数值为占位，标注“待 D8”）；
  - `crates/prisena-core/src/lib.rs` 只加一行模块声明；
  - `crates/prisena-schemas` 注册新的 wire 根类型：observe/advance/release/ack/reset 的请求与回执，Snapshot/Patch/Status/ResetRequired 事件，Coverage/Freshness/Issue；
  - 生成文件 `schemas/`、`src/generated/wire/`，只由 `bun run wire:write` 产生；
  - `docs/decisions/` 下一个 proposed ADR，编号按 [domain 指南](../agents/domain.md)在合入时分配；
  - `docs/ARCHITECTURE.md` 新建 “Storage Browser” 一节，并预建子节：Local、S3、HDFS、SFTP、FTP、IPC、Scheduler，减少之后的合并冲突。
- **交付**：只有类型和 trait，没有接入应用；没有可调用的未实现路径。
- **验收检查**：`cargo fmt --all -- --check`；`cargo test --workspace --locked`；`cargo clippy --workspace --all-targets --locked -- -D warnings`；`bun run wire:check`；`bun run build`；`bun test tests`。现有行为不变，因此不需要 native smoke。
- **合入后**：`contract.rs` 和 wire 根类型的修改一律走契约变更请求（CR，第 5.2 节）。
- **可并行**：WP3、WP-H0。

### WP3 锁序、同步命令与完成准入修复（波次 0；S–M）

- **目标**：修复现有路径中三个问题，作为后续迁移和 HDFS Stage E 的前置：
  - 慢的远程列举不再冻结主线程和其他窗口（B23）；
  - 列举变成可 request_stop/drain 的操作句柄；
  - 生产 Host 的 S3 列举接入已有的 `admit_completion`，撤销之后才到达的页不再提交（B24）。
- **依赖**：无。它修复的是现有代码，不依赖 WP0。
- **拥有路径**：
  - `crates/prisena-core/src/workspace_root.rs`：锁的作用域、预留→锁外 I/O→验证→提交、完成准入调用；
  - `src-tauri/src/host.rs`：`bind_local_workspace`/`bind_remote_workspace` 在 windows 锁内取 Root 锁的嵌套，以及同步命令 `get_window_workspace_root`/`remove_workspace_root`；
  - `crates/prisena-core/src/host.rs`：只限 workbench 查找相关部分；
  - `crates/prisena-core/src/connection_registry.rs`：只限完成准入所需的最小改动。
- **交付**：Root 状态查询改为不做 I/O 的快照；锁序固定；撤销后晚到的页被拒收。
- **验收**：
  - 单元测试：锁序、晚到页拒收；
  - native smoke：慢 S3 期间（本地 fake endpoint 或注入延迟），关闭 Root、操作其他窗口仍能及时响应。
- **注意**：这是对现有模型的修复，不引入新的浏览模型。WP7 之后会迁移同样的文件，所以 WP3 必须先合入。
- **可并行**：WP0、WP-H0。

### WP-H0 HDFS 契约对齐（文档；波次 0；S）

- **目标**：把完整设计中对 HDFS 的要求写进 HDFS 自己的契约，交 HDFS owner 接受。
- **依赖**：无；D3、D4 的结论回填。
- **拥有路径**：
  - `docs/HDFS_REMOTE_READING.md` 的 Discovery 一节：比较器为 Java 有符号字节字典序；浏览只用 `getListing(needLocation=false)`；Slice 与聚合控制器子账户；getListing 特殊返回的映射；不做 marker probe；不建磁盘索引；10000/5000/1024/256/20000 这组计数上限由 BrowserPolicy 接替的条件；
  - `docs/HDFS_CONNECTIONS.md` 的恢复表与 access 编辑规则：自动发现按 D3，编辑后的激活按 D4；
  - `docs/HDFS_IMPLEMENTATION_PLAN.md` 的 Stage E：把 WP0、WP2、WP3 列为前置。
- **交付**：一个文档 PR，经 HDFS owner 接受。
- **验收**：事实与相对链接核对、`git diff --check`。
- **可并行**：WP0、WP3；HDFS 团队可同时继续 Stage B–D。

### WP-H0b 修复 HDFS 列举预检的比较器（HDFS 轨道；波次 0；S）

- **目标**：修复已合入代码中的 H1 缺陷。`crates/prisena-hdfs-nn/src/listing.rs` 第 387 行在 `listing_preflight` 中用 `s.name.as_bytes() <= previous`（Rust 的无符号 `[u8]` 序）检查批内顺序和续列 marker；而 NameNode 按 Java 有符号字节序返回子项。按现状，只要目录里中英文名并存，整批都会被判为 `Failure::Protocol`。
- **依赖**：无。目录发现尚未接入界面，这个修复不改变任何用户可见行为。
- **拥有路径**：`crates/prisena-hdfs-nn/src/listing.rs` 及该 crate 的测试。由 HDFS 轨道认领，并与 HDFS 独立 worktree 的负责人确认没有并行改动。
- **交付**：
  - 改为有符号字节字典序比较：逐字节按 `i8` 比较，较短的前缀排在前面；
  - 补充单元测试，覆盖以下情形：
    - 首字节为中文（≥0x80）的名字与 ASCII 名字混排；
    - 前缀相同、在非 ASCII 与 ASCII 字节处分叉的名字（`ab` 与 `a中`）；
    - 跨批续列的 marker 比较；
    - 重复项与逆序依然被拒绝。
- **验收**：`cargo fmt --all -- --check`；`cargo test -p prisena-hdfs-nn --locked`；`cargo clippy --workspace --all-targets --locked -- -D warnings`；对应 B25 的单元层面。
- **可并行**：WP0、WP3、WP-H0。

### WP1 确定性观察仿真（原型 1；波次 1；M）

- **目标**：不依赖真实网络，证明观察核心的不变量。
- **依赖**：WP0。
- **拥有路径**：`crates/prisena-core/src/workspace_browser/sim/`（`#[cfg(test)]`），包括：
  - 虚拟时钟；
  - 可编程的 fake driver，覆盖五类来源：有序可续列 token、有序且区间一致、无序 handle、不可续列流、ServerReported（含截断与静默跳过）；
  - await 点注入器：在每个 await 点注入 create/delete/rename/同名替换/大小写改名/过期/撤销/慢消费者/旧回复；
  - 性质测试。
- **交付**：先单独提交一个 harness API 的小 PR，WP2、WP10a、WP11a、WP-H1 都会引用它；然后提交完整的性质测试集。
- **验收**：B01、B02、B04、B05、B07、B08、B09、B10、B12、B21、B22（规则层面）、B25（比较器层面）、B30（规则层面）。
- **可并行**：与 WP2 同时进行。

### WP2 观察核心（波次 1；关键路径；L）

- **目标**：实现 StorageBrowser 的状态与提交逻辑，包括：
  - resident/pinned 与展示 ID；
  - 证据区间与合格缺失判断，按 CompletenessBasis 区分移出投影与 ServerReported 镜像；
  - 每个目录单一提交者；
  - OperationSlice 与 DispatchTicket 三段式授权，完成规则按来源冻结；
  - 调度与预算账目；
  - delivery/ack/reset；
  - Quarantined，按 Connection/endpoint 暂停。
- **依赖**：WP0；测试依赖 WP1 的 harness。
- **拥有路径**：`crates/prisena-core/src/workspace_browser/` 下除 `sim/`、`driver/`、`contract.rs` 之外的文件。建议拆为 `projection.rs`、`reconcile.rs`、`evidence.rs`、`delivery.rs`、`scheduler.rs`、`authority.rs`、`policy.rs`、`settle.rs`。
- **交付**：一个可由 fake driver 驱动的完整核心，尚未接入应用。
- **验收**：WP1 的全部性质测试在真实核心上通过；另加 B11、B12、B13 的核心层面。
- **可并行**：WP1、WP4、WP5、WP6、WP-H1。

### WP4 Local Driver 与本地 watcher（原型 2，转为 Driver；波次 1；L）

- **目标**：实现 Local 的 Namespace Driver：
  - 共享 RootHandle；
  - 逐级 `openat(O_DIRECTORY|O_NOFOLLOW)`，并用 dev+ino+birthtime 校验身份；
  - 观察期间持有目录流前向续读；
  - 确切名 probe：用 getattrlistbulk 返回名字的原始字节；
  - 按卷记录比较规则（`_PC_CASE_SENSITIVE`）；
  - FSEvents 提示流：dispatch queue、WatchRoot、FlushAsync；
  - 无 MNT_LOCAL 的卷降级为轮询；
  - O_RESOLVE_BENEATH/O_NOFOLLOW_ANY 只在运行时 OS 版本门控后叠加使用。
- **依赖**：WP0；watcher 部分依赖 D5。
- **拥有路径**：
  - `crates/prisena-core/src/workspace_browser/driver/local/`；
  - RootHandle 的放置由 WP4 决定：优先放在已有 `SecureDirectory` 所在的 `crates/prisena-format-plugin-host/src/candidate_fs.rs` 旁边，没有依赖隔离理由时不新建 crate。WP4 拥有 `candidate_fs.rs` 的相关改动。
- **交付**：Driver 加平台测试；原型测量数据（首屏、事件可见延迟、峰值内存、FD），供 D8 使用。
- **验收**：
  - B03、B22、B31（Driver 层面）；
  - 平台测试在大小写敏感和不敏感的 APFS 上各跑一遍（可用 `hdiutil` 创建临时磁盘映像）；
  - 在 validate 与 opendir 之间注入替换，越界列举的次数为 0。
- **注意**：不改 `workspace_root.rs`。识别与 Open 改用 RootHandle 的接线在 WP7。
- **可并行**：WP1、WP2、WP5、WP6、WP-H1。

### WP5 S3 Driver（波次 1；M–L）

- **目标**：实现 S3 的 Namespace Driver：
  - 流式、有界的 XML 解析，在分配之前限界；
  - 请求带 `encoding-type=url`；
  - 保留 Size/LastModified/ETag；
  - 统计无法表示的条目；
  - 通用桶用 StartAfter 重取窗口；
  - 目录桶标为 NotQualified，兼容端点一致性为 Unknown；
  - 每个 HTTP attempt 前过 gate，提交前过 admit_completion；
  - 两种 lease 获取方式（Root 级、每轮）由策略选择，默认值见 D2。
- **依赖**：WP0；lease 的默认值依赖 D2。
- **拥有路径**：`crates/prisena-core/src/workspace_browser/driver/s3/`；`crates/prisena-core/src/remote_discovery.rs` 的内部重构。现有 `S3DiscoveryClient::list_directory` 的对外行为保持不变，直到 WP7 切换。
- **交付**：Driver 加单元测试，覆盖畸形或超大响应、200 OK 但 XML 无效、XML 无法表示的 key、目录桶响应。
- **验收**：B16、B24（Driver 层面）；现有 S3 浏览行为不变。
- **注意**：不改 `workspace_root.rs` 和 `src-tauri/src/remote_roots.rs`。Root 生命周期 lease 的调整在 WP9 按 D2 进行。
- **可并行**：波次 1 的其他工作包。

### WP6 前端投影与 Explorer（波次 1；L）

- **目标**：
  - 一个纯 reducer：应用 Snapshot/Patch/Status/ResetRequired，校验 epoch 与 base，处理窗口回收与锚点；ACK 只在 reducer 实际应用之后发出；reset 锁存一次，等待恢复握手；
  - Explorer：发出兴趣与定位意图，显示覆盖范围、新鲜度和暂停原因，不显示协议细节；
  - 有序来源的区间选择。
- **依赖**：WP0 生成的类型与验证器。
- **拥有路径**：
  - 新文件 `src/workbench/workspaceBrowserReducer.ts` 和 `src/workbench/useStorageBrowser.ts`（命名可调整）；
  - `src/components/explorer/` 中与投影和状态显示相关的改动；
  - `src/i18n/en.ts` 中 `storageBrowser.` 前缀的键；
  - `tests/workspace-browser-*.test.ts`。
- **交付**：可以用 mock 事件流驱动的前端。Browser Mock 只作为展示证据。
- **验收**：Bun 测试覆盖 B09、B10 的前端部分；`bun run build`；浏览器视觉检查（system/light/dark/最小窗口、键盘与焦点）；B20 的前端部分。
- **注意**：不改 `nativeInspectorApi.ts` 中的现有命令，接线在 WP7；不手写 wire 类型。
- **可并行**：波次 1 的其他工作包。

### WP-H1 HDFS Namespace Driver（HDFS 轨道；波次 1 起；M）

- **目标**：实现浏览器 Driver 接口的 HDFS 版本：
  - 只用 `getListing(needLocation=false)`；
  - 比较器为 Java 有符号字节字典序；
  - 每批最多 4096 条 status，拆成最多 500 条的公开页，剩余部分计费保留；
  - Slice 直接采用 HDFS 发现额度：15 s、64 批、192 次 attempt、64 MiB；
  - 特殊返回的映射；
  - 预算记在聚合控制器的子账户下；
  - KDC/NN 失败分类。
- **依赖**：WP0、WP-H0、WP-H0b。实际联网还需要 HDFS 实现计划中尚未完成的 Host 获取调用方与发现阶段（[#814](https://github.com/prisena/prisena/issues/814)）；在那之前用 mock NameNode fixture 开发。
- **拥有路径**：`crates/prisena-core/src/workspace_browser/driver/hdfs/`。建在已合入的 `crates/prisena-hdfs-nn` 列举之上（批次预检、500 条公开页、一次性 ServerCursor），不另写一套 NN 列举；如何复用由 HDFS 轨道决定。
- **交付**：Driver 加 mock NN 一致性测试。
- **验收**：B25、B26、B27、B28、B30（mock 层面）；断言从不请求 locations。
- **注意**：由 HDFS 轨道拥有；不改变 HDFS 的凭证、保护、RPC 白名单或额度。
- **可并行**：波次 1 的其他工作包，以及 HDFS 计划的 Stage B–D。

### WP7 集成与迁移（波次 2；关键路径；单 Agent；L）

- **目标**：把 StorageBrowser 接入应用，并迁移 Local 与 S3：
  - Tauri 命令与 Channel：observe/advance/release/ack/reset；
  - owner 从 native 调用方和文档代次取得，不信任 WebView 传入的 Window ID；
  - 文档重载时退役旧代次的 lease；
  - registry→Root 的 Rebinding（按 D4）；
  - 识别与 Open 改用共享 RootHandle；识别缓存绑定指纹与规则版本，不再按显示路径沿用；
  - 错误分类贯通到 wire（修复 `workspace_root.rs` 第 822–838 行的合并）；
  - 新旧路径用双轨开关并存，Local/S3 达到 parity 后删除旧路径。
- **依赖**：WP2、WP3、WP4、WP5、WP6 已合入；D4。
- **拥有路径**：
  - `crates/prisena-core/src/workspace_root.rs`
  - `src-tauri/src/host.rs`
  - `crates/prisena-core/src/host.rs`（浏览器相关部分）
  - `src/api/nativeInspectorApi.ts`（浏览器相关部分）
  - `src/workbench/useWorkspaceSources.ts`
  - `crates/prisena-format-plugin-host/src/recognition.rs`（RootHandle 接线）
  - `crates/prisena-core/src/source_authority.rs`（Open 的 RootHandle 接线）
  - `docs/ARCHITECTURE.md` 的浏览器一节
- **交付**：在手动刷新下与现状 parity；自动同步默认关闭。
- **验收**：全部自动检查；按 [LOCAL_ACCEPTANCE](../LOCAL_ACCEPTANCE.md) 做 native smoke；B13、B20、B23、B24；迁移前后对比首屏、内存和请求数。
- **可并行**：同期只允许 WP10a、WP11a，它们不碰这些路径。

### WP8 Local 自动同步（波次 2b；M）

- **目标**：启用 FSEvents 驱动的校准；处理 sleep/wake、RootChanged、overflow 和网络卷降级；确定 Local 的 BrowserPolicy 数值（D8）。
- **依赖**：WP7、WP4；D5、D8。
- **拥有路径**：`workspace_browser/driver/local/` 的启用部分；`workspace_browser/policy.rs` 的 Local 一节；ARCHITECTURE 的 Local 子节。
- **验收**：
  - native：B03、B08、B11（Local）、B20、B22、B31；
  - 性能：事件到 UI 的 p95（目标 <1 s，待测）、百万项目录的内存上界。
- **可并行**：WP9。

### WP9 S3 窗口刷新（波次 2b；M）

- **目标**：
  - 按窗口做预算化刷新，可见的优先，后台公平；
  - EndpointHealth 熔断；429/503 时退避；
  - 按 D2 设定 lease 获取方式，并更新 S3 与凭证文档。
- **依赖**：WP7、WP5；D2、D8。
- **拥有路径**：
  - `workspace_browser/driver/s3/` 的启用部分；
  - `policy.rs` 的 S3 一节；
  - `src-tauri/src/remote_roots.rs`（lease 生命周期，按 D2）；
  - [S3 remote reading](../S3_REMOTE_READING.md)；
  - D2 改变行为时，还包括 [Credential Vault](../CREDENTIAL_VAULT.md)。
- **验收**：B11（S3）、B15、B16、B24；性能：每轮请求数与窗口数成正比，而不是与目录大小成正比。
- **可并行**：WP8。

### WP10a SFTP Driver 与协议 harness（D6 之后；L）

- **目标**：实现只读浏览的 SFTP Namespace Driver：
  - handle 生命周期；响应按 request id 加 handle incarnation 归属；
  - 有界 read-ahead；
  - EOF 只作 ServerReported 证据；
  - LSTAT probe，语义为 PathResolvable；
  - 取消结算：收齐所有回复 → CLOSE → 等 STATUS；超时则 retire channel；
  - 浏览与读取分用不同 channel；
  - 用容器化 OpenSSH 做 harness。
- **依赖**：WP0、WP1 的 harness API；D6（库选型与依赖采用）。
- **拥有路径**：
  - `crates/prisena-core/src/workspace_browser/driver/sftp/`；
  - SFTP 相关的依赖条目：一次只做一个依赖 PR，manifest、lock、inventory 和许可证记录一起提交；
  - 协议 harness 放在 `spikes/storage-browser-sftp/`，与 HDFS 的做法一致，不进入 Cargo workspace。
- **验收**：
  - 协议库证明：B06、B12、B21、B22（SFTP）；
  - 10 万/100 万项目录的单遍时间与内存；
  - 清理之后 handle 与 channel 归零。
- **可并行**：WP7、WP11a。

### WP11a FTP/FTPS Driver 与协议 harness（D7 之后；L）

- **目标**：实现只读浏览的 FTP/FTPS Namespace Driver：
  - 控制连接与数据连接的状态机；
  - 优先 EPSV；用 PASV 时忽略服务端给出的 IP；
  - PROT P；数据连接要求 TLS close_notify；
  - MLSD 有界解析；LIST 降级只在 D7 允许时提供，否则为 NotQualified；
  - CompletenessBasis 区分 ServerReported 与 KnownTruncated（识别 Pure-FTPd 的截断文本），投影采用镜像语义；
  - 取消时先关数据连接再发 ABOR，默认 retire 控制连接；
  - 用容器化的 vsftpd、Pure-FTPd、ProFTPD 做 harness。
- **依赖**：WP0、WP1 的 harness API；D7。
- **拥有路径**：`crates/prisena-core/src/workspace_browser/driver/ftp/`；FTP 相关的依赖条目；协议 harness `spikes/storage-browser-ftp/`。
- **验收**：
  - 协议库证明：B06、B14、B21；
  - 与 vsftpd `require_ssl_reuse=YES` 互通；
  - FTPS 只收到 TCP FIN 时不判为完成。
- **可并行**：WP7、WP10a。

### WP10b、WP11b 连接配置、凭证与信任 UI（波次 3；由 Connections owner 串行；各 L）

- **目标**：
  - 在 Connection 配置的 tagged union 中加入 SFTP 与 FTP 变体，并做 settings 迁移；
  - native 凭证输入：新的 vault-static envelope；
  - SSH host key 与 FTPS 证书的信任记录，以及核对 UI；
  - Mounted Root Check；
  - 把 Driver 接入 Browser，并启用预算化校准。
- **依赖**：WP7，以及对应的 a 段；D6/D7。settings 版本号由 Connections owner 统一分配：HDFS 已经使用 local V6/portable V5（#871 已合入），SFTP、FTP 依次使用之后的版本。
- **拥有路径**：
  - `crates/prisena-core/src/application_settings.rs`；
  - `connection_registry.rs` 中的协议变体；
  - `src-tauri/src/macos_credential_sheet.rs` 或新的 sheet；
  - `src/components/connections/`；
  - Credential Vault 文档；
  - 新的 SFTP、FTP 指南。
- **验收**：全部自动检查；native 验收：凭证导入、信任变化（B14）、浏览、断线恢复；system/light/dark/最小窗口与键盘。
- **可并行**：WP10b 与 WP11b 互相串行；两者都可以与 WP-H2 并行。HDFS 的 Connection 变体由 HDFS 轨道在 Stage E 完成，三者共用同一个 settings 迁移顺序。

### WP-H2 HDFS 浏览启用（HDFS Stage E 合并点；组合包：HD-1…HD-6）

- **组成**（2026-10-31，[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)）：WP-H2 = HD-1…HD-6，前置 HD-0（决定与文档）与 HD-8（验收 fixture）；HD-9 可选；HD-7（D3 自动校准）在 WP-H2 native 验收之后合入。卡片见本节的 E 线。
- **目标**：把 WP-H1 的 Driver 接入 Browser；实现 Mounted Root Check；按 D3 决定是否启用自动校准；按 D4 处理编辑后的重绑定。
- **依赖**：WP7、WP-H1；HDFS Stage C1（Host 凭证与保护；按 ADR-0245 D-H1，不再依赖整个 Stage C）以及 Stage E 的其余部分；D3、D4。
- **拥有路径**：HDFS 轨道在 Stage E 中拥有的文件，逐卡见 HD-1…HD-6。浏览器侧只使用已冻结的接口。
- **验收**（按 ADR-0245 的路径，完整清单见 HD-6 与 CP-H2；原 B25–B30 即 B-HD7–B-HD12）：
  - native 验收（owner，HD-8 fixture 的 `browse` 配置）：B-HD1、B-HD6–B-HD8、B-HD11、B-HD13–B-HD18、B-HD20。其中 B-HD13 要求该 principal 在 NN audit 中没有 `cmd=open`、文件 atime 不变、Host 没有建立任何 DataNode 连接；
  - 只有设计正确性证据：B-HD9（原 B27）、B-HD12（原 B30）；
  - B-HD10（原 B28）在 HD-7 之后验收。
- **可并行**：WP10b、WP11b。

### WP-H3 Activation / Open As 衔接（HDFS Stage F；组合包：HD-10…HD-16）

- **组成**（2026-10-31，ADR-0245）：WP-H3 = HD-10…HD-16（Stage F，含 Reader 侧的 C2）；选择意图的衔接本身是 HD-15。卡片见本节的 E 线。
- **目标**：把浏览器的两种选择意图——“打开此位置当前的对象”和“打开先前观察到的同一对象”——接到 HDFS 的 Activation Observation 与 Open As。浏览器本身不发起任何位置或 token 请求。
- **依赖**：WP-H2；HDFS Stage F（含 C2）。
- **验收**：HDFS Stage F 的 exit evidence；B18 的 HDFS 部分（即 B-HD39）；完整清单见 HD-15、HD-16 与 CP-H3。

### 波次 4 卡片说明

以下卡片属于波次 4（第 3.1 节），按 A–E 五条线排列。WP12、WP13、WP14 的卡片由各自的设计调研压缩而来；验收 ID（B-R*、B-I*、B-M*/B-K*）的完整场景见对应的研究文档：[SFTP/FTPS 读取](storage-browser-sftp-ftps-reading-20261031.md)、[超大目录](storage-browser-index-d9-20261031.md)、[远程 marker 与 Catalog](storage-browser-remote-markers-catalog-20261031.md)。

### WP-P 新路径性能与 parity 证据（波次 4 A 线；进行中；M）

- **目标**：测量新路径（Storage Browser）并与旧路径对照，为 WP-F 的门槛、D8 的复核与 D9 的触发判定提供数据：
  - Local、S3、SFTP、FTPS 的首屏、内存上界、事件到 UI 的 p95，以及请求数与窗口数的关系；
  - 大目录的可达范围与排序：每个来源上新路径能到达多少条目、按什么顺序，与旧路径对照，得出 parity 结论；
  - D8 标注统一改为“已按授权采纳，测量可修正”：改代码注释与现行指南里的标注，不改已接受 ADR 的正文；测量要求修正数值时，数值与标注一起改。
- **依赖**：WP7、WP8、WP9、WP10b、WP11b 已合入（#932–#937）。SFTP/FTPS 轮次需要协调者安排的容器时段。
- **拥有路径**：
  - WP-P worktree 内新增的测量文件（`#[ignore]` 测试或 example，不新增依赖）；
  - 测量记录 `docs/research/storage-browser-performance-20261031.md`（新）；
  - `workspace_browser/policy.rs` 等处的 D8 标注，以及测量要求时的数值修正；`docs/ARCHITECTURE.md` 等现行指南中的 D8 标注。
- **交付**：结果表（标明环境与证据类别）；每个来源的 parity 结论；D8 修正（如有）；WP13-M 的触发数据写在同一份记录的单独一节。
- **验收**：命令、环境与原始结果可复现；改代码时跑 Rust 三项检查；文档事实与链接核对。证据类别为性能（测试环境），不能替代 native 验收。
- **注意**：parity 结论直接用于 D9 的 parity 规则（第 2 节补充（二））：任何来源上，新路径可达的条目少于旧路径，或者排序不如旧路径，就视为 T1 已满足，WP13-A/WP13-C 成为 WP-F 的前置候选。
- **可并行**：WP-A0、WP12、WP13、WP14、HDFS 轨道；容器时段与 WP12b、WP12c、WP14-4 排他。

### WP-A0 owner 原生验收包（波次 4 A 线；文档；进行中；S）

- **目标**：把 WP3、WP7、WP8、WP9、WP10b、WP11b 的 owner native 验收合成一份一次做完的 run-sheet，放在 [LOCAL_ACCEPTANCE](../LOCAL_ACCEPTANCE.md)。同时纳入 ADR-0243 T1 要求的一步：Local 与一个远程来源各打开一个不少于 100,000 项的目录，记录覆盖披露是否看得懂、是否阻碍工作流（WP13-M 第 5 项，B-I3）。
- **依赖**：WP3、WP7–WP11b 已合入（#918、#932–#937）。
- **拥有路径**：`docs/LOCAL_ACCEPTANCE.md` 中的 run-sheet 一节。现有的 WP7、WP8、WP9、SFTP WP10b、FTPS WP11b 各节只做引用与去重，不改它们的验收条件。
- **交付**：按顺序执行的 run-sheet：构建与环境记录（commit、build selection、App/Worker 对、macOS 版本）；每一步对应的验收 ID 与证据类别；结果回报到 #912 的位置。run-sheet 分块：Local/S3 的三块（WP3 与 WP7、WP8、WP9）是 WP-F 的门槛；SFTP、FTPS 两块（WP10b、WP11b）是 SFTP/FTPS 在默认路径上开放的门槛，不是 WP-F 的门槛。
- **验收**：事实、命令与相对链接核对；`git diff --check`。run-sheet 本身不是验收；owner 执行之后才产生原生验收证据。
- **可并行**：WP-P、WP12、WP13、WP14。

### WP-F 默认切换到 Storage Browser 路径（波次 4 A 线；M）

**2026-11-03 candidate:** [ADR-0253](../decisions/0253-default-to-local-and-s3-storage-browser-with-explicit-protocol-opt-in.md)
implements the Local/S3 default, explicit legacy fallback and retained protocol
opt-in in an isolated candidate. The [gate inventory/run-sheet](storage-browser-default-path-gates-20261103.md)
records prior evidence and remaining merge/default-native gates. This is not a
WP-F merge or native-completion claim; WP-L remains later.

- **目标**：让 Storage Browser 路径成为默认。旧路径保留为显式回退开关（例如 `PRISENA_STORAGE_BROWSER=0`；现有的 `PRISENA_STORAGE_BROWSER_LEGACY` 已能强制旧路径），至少保留到 WP-L。
- **门槛**：
  - WP-P 的 parity 结论没有倒退，或者差距已补齐、已明确接受（第 2 节补充（二））；
  - owner 完成 WP3、WP7、WP8、WP9 的 native 验收，即 WP-A0 中 Local/S3 的三块；WP10b、WP11b 的块不是 WP-F 的门槛；
  - D8 已采纳（2026-10-31 授权委托）。
- **依赖**：WP-P、WP-A0 与上述门槛。parity 倒退时，协调者选定的 WP13-A 或 WP13-C 先合入，或者差距已在 #912 明确接受。
- **拥有路径**：
  - 开关：`crates/prisena-core/src/workspace_browser/application.rs` 中读取环境变量的部分；`src-tauri/src/host.rs` 中的 `storage_browser_enabled` 及开关相关部分；
  - 文档：`docs/ARCHITECTURE.md` 的开关说明、`docs/LOCAL_ACCEPTANCE.md` 的启动说明、`README.md`、`CHANGELOG.md`。
- **交付**：
  - 默认路径切换；回退开关；同步文档。回退开关下，旧路径上 SFTP/FTPS 的只读规则（ADR-0240 第 8 项、ADR-0241 第 9 项）照常适用；
  - SFTP/FTPS 在默认路径上仍不开放：保持现有的拒绝行为（`unsupportedConnectionProtocol`、`unsupportedProtocol`），或者放在单独的显式开关之后，直到各自的 native 验收（WP-A0 中 WP10b、WP11b 的块）通过。这样不会悄悄推翻 owner 亲自接受的“SFTP/FTPS 只在 opt-in 路径上提供”；
  - 一份短 ADR，记录这次默认路径变化；给 ADR-0240、ADR-0241 加状态前言，正文不改。
- **验收**：
  - 全部自动检查通过（Rust 三项、`bun run build`、`bun test tests`、`bun run wire:check`）；
  - 默认路径上的 native smoke，由 owner 执行。
- **注意**：与 WP12f 在 `src-tauri/src/host.rs` 上的先后按第 5.2 节处理；WP-F 不改 `workspace_root.rs`。
- **可并行**：WP12、WP13、WP14 中不碰上述文件的卡片。

### WP-L 删除旧 RootSource 路径与开关（波次 4 A 线；M–L）

> Implementation checkpoint (2026-11-05): WP-F merged as #982. WP-L removes
> the legacy commands, listing/cursor cache and fallback selector while retaining
> original native RootHandle/S3 AccessLease handoff and independent Session/Run
> ownership. HDFS/SFTP/FTPS protocol opt-in remains separate. The
> [historical harness record](storage-browser-legacy-harness-retirement-20261105.md)
> retains dual-path source and result identities; current harnesses keep Browser
> cohorts. Final automated/native verification and publication remain separate.

- **目标**：删除旧的 RootSource 路径、它的 native 命令与前端调用，以及 WP-F 留下的回退开关。
- **门槛**：
  - WP-F 已合并；
  - owner 在默认路径上完成 native 验收；
  - 没有未解决的 parity 问题。
- **拥有路径**：以 WP7 接线时的文件为主：`crates/prisena-core/src/workspace_root.rs`、`src-tauri/src/host.rs`、`crates/prisena-core/src/host.rs`、`src-tauri/src/remote_roots.rs`、`crates/prisena-core/src/connection_registry.rs`（如有）、`crates/prisena-core/src/remote_discovery.rs`（如有）、`crates/prisena-core/src/workspace_browser/application.rs`（开关）、`src/api/nativeInspectorApi.ts`、`src/workbench/useWorkspaceSources.ts` 中的旧路径部分与开关；`docs/ARCHITECTURE.md`、`docs/PRODUCT_MAP.md`、`README.md` 中对旧路径与开关的描述。
- **验收**：
  - 全部自动检查；
  - native smoke；
  - ARCHITECTURE、PRODUCT_MAP、README 同步更新。
- **注意**：
  - 先后按第 5.2 节：WP-L 排在同期进行中的 WP12f、WP14-2、HD-3、HD-6 之后；其中尚未开工的卡片，在 WP-L 合入后从新的 main 开分支。同期不开其他改这些文件的 PR；
  - SFTP/FTPS 的默认路径门（拒绝行为或单独开关）不随回退开关删除，除非它们的 native 验收已经通过；
  - 只针对旧路径的已接受规则（例如 ADR-0240 第 8 项、ADR-0241 第 9 项）随旧路径失去对象；按 [domain 指南](../agents/domain.md)判断是否需要加状态前言，正文不改。
- **可并行**：不与改同一组文件的卡片并行。

### WP12 总览（波次 4 B 线；ADR-0242）

D10 已决（[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)）：SFTP 与 FTPS 只提供显式“捕获副本”profile。Host 把一个普通文件顺序复制成 Session 范围的本地副本，Format Worker 只读这份副本的描述符；不新增 Reader 角色，Worker 拿不到任何 SFTP/FTPS 凭证。WP-F 之后，SFTP/FTPS（连同 Open Copy）在默认路径上开放与否，取决于 WP10b、WP11b 的 native 验收（见 WP-F 卡）。

| 卡片 | 标题 | 依赖 | 规模 | 可并行 |
| --- | --- | --- | --- | --- |
| WP12-0 | ADR-0242 与计划更新（文档） | 无 | S | 全部 |
| WP12a | 捕获内核（先拆出 a0：trait 冻结） | WP12-0 | M（a0 为 S） | a0 合入后与 b、c、d 并行 |
| WP12b | SFTP 捕获传输 | a0 | L | c、d、e |
| WP12c | FTPS 捕获传输 | a0；WP11b 已合入 | L | b、d、e |
| WP12d | `capturedCopy` 来源形态 | WP12-0 | M | a、b、c；proto 与 HDFS 轨道串行 |
| WP12e | Parquet 副本来源与证据标签 | d | M | b、c、f |
| WP12f | Host Open Copy 编排（先拆出 f0：WebView wire） | a、d、b（c 可后接）；f0 只依赖 WP12-0 | L（f0 为 S） | f0 与 b、c 并行 |
| WP12g | Explorer 与 Tab 前端 | f0、e；最终 smoke 需要 f | M | f 的后半、h |
| WP12h | 文档、安全与 owner 验收包 | b、c、e、f、g | S–M | 收尾 |
| WP12-L | SFTP 实时句柄 profile | ADR-0242 的 R4 触发条件 | — | 不排期 |

- **关键路径**：a0 → b → f → g → owner native 验收。SFTP 先打通端到端，FTPS 随后接到同一个 f 的接缝上。
- **批次**（受第 3.1 节约 3 个构建型 Agent 的上限约束）：第一批 a（含 a0）、d、b（a0 合入后）；第二批 c、e、f0；第三批 f、g；最后 h。
- **WP12 内部检查点**：
  - CP-R1（a0、d 合入）：trait 与私有契约冻结，声明 schema v11 生成一致。证据：设计正确性。
  - CP-R2（b、f 合入，SFTP 端到端）：SFTP 容器上 Open Copy → Preview → SQL 的 native smoke；B-R1、B-R3、B-R12、B-R19。证据：协议库证明、原生 smoke。
  - CP-R3（c 接入）：FTPS 走同一流程；B-R2、B-R10、B-R13、B-R30。证据：协议库证明、原生 smoke。
  - CP-R4（g、h 合入）：owner 执行验收包（B-R8、B-R14、B-R16、B-R20、B-R23、B-R24、B-R26、B-R27）；性能 M1–M4 有记录。证据：原生验收、性能。

### WP12-0 ADR-0242 与计划更新（波次 4 B 线；文档；S）

- **目标**：采纳 ADR-0242，把 D10 的结论写进本计划（第 1、2、3、4、8 节）与决策索引。
- **依赖**：无。
- **拥有路径**：ADR-0242、`docs/research/storage-browser-sftp-ftps-reading-20261031.md`、`DESIGN_DECISION.md` 的索引条目；本计划由协调者统一修改。
- **交付**：随波次 4 的设计入库一起提交，ADR-0140 的状态前言（partial refinement，尚未实现）也随同加入。SECURITY.md 信任模型的修改放在实现 PR（WP12h）。
- **验收**：事实与相对链接核对；`git diff --check`。

### WP12a 捕获内核与共享 source kernel 接缝（波次 4 B 线；M，先拆 a0）

- **目标**：在 `prisena-core` 建立协议无关的捕获内核；不含协议代码，不改 Browser 契约。
  - **a0（S，先合入）**：只冻结类型与 trait：`CaptureTransport`、`CaptureRequest`（保留的捕获授权）、`CaptureSink`、`CaptureObservation`/`CaptureWitness`、`CaptureFailure`、`CaptureProgress`，以及供 b、c 写测试的内存 fake transport。
  - **其余**：`CaptureStore`（0700 目录，逐级 no-follow，启动清理）；`CaptureFile`（`O_CREAT|O_EXCL|O_NOFOLLOW|O_CLOEXEC`、0600 创建，写入任何字节之前 unlink 并确认 `nlink == 0`）；`CaptureQuota`（D8 值：进程 2 GiB、单次 512 MiB、进程 2 个并发、每 Binding 1 个、可用空间下限 2 GiB，传输前预留）；2 线程的独立捕获运行时与有界写队列；内存账户接入 Browser 进程级 scheduler；前台连接尝试的扣减接缝。
- **依赖**：WP12-0；不依赖 WP11b。
- **拥有路径**：新目录 `crates/prisena-core/src/captured_copy/`；`crates/prisena-core/src/lib.rs`（一行模块声明）；`workspace_browser/scheduler.rs`（需要时加一个 `pub(crate)` 扣减入口，不改数值）；`workspace_browser/policy.rs` 中新增的 `captured_copy` 一节；`docs/ARCHITECTURE.md` 的新子节 “Captured copies (WP12)”。
- **验收**：设计正确性：B-R7、B-R8、B-R21，B-R9 的内核部分，以及 unlink 后无名字、崩溃后无残留、写入中的 ENOSPC 映射为 `captureDiskSpace`；Rust 三项检查；`bun run format-host:check`（Host 仍然 engine-free，没有新依赖）。
- **可并行**：a0 合入后，与 b、c、d 并行。
- **注意**：`scheduler.rs`、`policy.rs` 与 WP-P 冲突，只追加新节；不新增依赖（`sha2`、`rustix` 已在 `prisena-core`）。

### WP12b SFTP 捕获传输（波次 4 B 线；L）

- **目标**：在 SFTP Driver 里实现 `CaptureTransport`：为读取建一条专用新连接（pin 与算法沿用浏览）；`LSTAT` 普通文件 → `OPEN(READ)` → `FSTAT` 一致 → 流水线 `READ`（按 request id 归属，短读有界补读，每 64 MiB 一次 `FSTAT`）→ `READ@size` 为 EOF → `FSTAT` 一致 → `CLOSE` 返回 OK → `LSTAT` 一致；清理沿用 Driver 的票据（ADR-0237 第 7 项）。
- **依赖**：a0；不依赖 d、f。
- **拥有路径**：`workspace_browser/driver/sftp/`（`wire.rs` 增加 OPEN、READ、FSTAT、DATA 的有界编解码；`engine.rs` 的 `Op`；新文件 `capture.rs`；测试与脚本服务端；`harness.rs` 的 `capture-*` 场景）；`spikes/storage-browser-sftp/README.md` 的场景表。
- **验收**：设计正确性：B-R3、B-R5、B-R6、B-R7、B-R9、B-R12（逻辑）、B-R15、B-R17、B-R18（SFTP）、B-R22，在途回复字节不超过 channel 队列与窗口；协议库证明（容器，由协调者安排）：`capture-ok`、`capture-change`、`capture-cancel-{slow,stalled}`、`capture-rekey` 与 netem 吞吐（M2）；Rust 三项检查。
- **可并行**：c、d、e。
- **注意**：不复用浏览连接（R2 背压耦合）；单次捕获字节低于 `REKEY_SAFE_BYTES`；改到 russh 相关路径时执行 ADR-0237 的升级门（本卡不改 pin）。

### WP12c FTPS 捕获传输（波次 4 B 线；L）

- **目标**：在 FTPS Driver 里实现 `CaptureTransport`：新控制连接上 `TYPE I` → `MLST`（file、size、modify、unique）→ `SIZE`（FEAT 提供时）；一条 EPSV 数据连接，恢复控制会话，证书等于 pin；`RETR` 不发 REST；结束需要 `close_notify` → EOF → 226/250；之后 `MLST`/`SIZE` 与 unique 一致，然后 `QUIT`；取消沿用 ADR-0236 第 7 项。
- **依赖**：a0；WP11b 已合入（#937），从合入后的 main 开分支。
- **拥有路径**：`workspace_browser/driver/ftp/`（`control.rs` 增加 `TYPE`、`SIZE`、`MDTM`、`RETR`，FEAT 识别 SIZE/MDTM；新文件 `retrieve.rs`、`capture.rs`；`fake_server.rs`、`tests.rs`、`harness.rs`）；`spikes/storage-browser-ftp/README.md` 的场景表。
- **验收**：设计正确性：B-R3、B-R6、B-R7、B-R10、B-R11、B-R13（逻辑）、B-R17（FTPS 首次接触不读 vault）、B-R18（FTPS）、B-R30；协议库证明（容器）：Pure-FTPd 与 ProFTPD 上的 `capture-ok`、`capture-change`、`capture-cancel` 与不提供 SIZE 的服务端（M3）；Rust 三项检查。
- **可并行**：b、d、e。
- **注意**：harness 结果可能与 WP-P 的测量冲突，结果各用各的子目录。

### WP12d `capturedCopy` 来源形态（波次 4 B 线；M）

- **目标**：建立协议无关的“已捕获副本”来源形态：
  - 私有 proto：`SourceAuthority.scope` 新增 `CapturedCopySourceAuthority captured_copy = 4`（描述符 ticket 与有界的非秘密来源信息），重新固定描述符哈希；
  - Host：`DelegatedSource::captured_copy(...)`，按 ADR-0165/0216 以 Submit-owned rights 交付描述符；
  - Worker runtime：`AdapterSourceAuthority::captured_copy_file()`；
  - 插件声明：`sources` 新增 `capturedCopy`，声明 schema 升到 v11；Host 准入时拒绝未声明的插件（形状只能是 File）。
- **依赖**：WP12-0；不依赖 a、b、c（测试用本地临时文件代替副本）。
- **拥有路径**：`crates/prisena-format-plugin-contract/proto/format_worker.proto` 与该 crate 的相关校验；`crates/prisena-format-worker-runtime/src/source.rs`；`crates/prisena-core/src/source_authority.rs`；`crates/prisena-format-plugin-host/` 的来源形状校验；`scripts/format-plugins.ts` 与声明 schema；生成文件（只由 `bun run format-plugins:write` 产生）；`docs/PLUGINS.md` 的 `sources` 表与 “Bounds and authority”。
- **验收**：设计正确性：proto 往返、字段上限、拒绝伪装成本地路径、未声明的插件被拒（B-R25）、描述符只读且按 ticket 一次性领取；`bun run format-plugins:check`、`bun run default-worker:check`、`bun run format-host:check`、Rust 三项检查。
- **可并行**：a、b、c。
- **注意**：proto 与 HDFS 轨道串行（第 5.2 节）。WP14 不改声明 schema，与本卡没有声明冲突。

### WP12e Parquet 副本来源与证据标签（波次 4 B 线；M）

- **目标**：Parquet 插件接收 `capturedCopy`：`open_session` 的副本分支（本地 reader 加 `SessionSource::CapturedCopy`）；概览来源 `source_revision = "sha256:<hex>"`、远程展示路径、注明精度的修改时间；Document 的来源事实（访问标签、复制时间、检查依据、局限句）；Preview、Page detail、Page bytes 与 Query 的 Run Evidence 标签；用合成来源重新录制 Browser Mock 的副本 Document。
- **依赖**：d。
- **另外交付 M1（B-R29）**：在 `prisena-parquet` 的测试里用计数的 `ParquetRandomAccess` 包装本地 fixture（demo、TPC-H 默认页、8 MiB 页），测现有远程 Open 的 source bytes 与文件大小之比，检验 ADR-0242 背景第 4 点的推断与 512 MiB 上限；结果交 WP12h 汇总。不需要容器。
- **拥有路径**：`plugins/formats/parquet/plugin.json`（`sources` 加 `capturedCopy`）与生成文件；`plugins/formats/parquet/native/src/{lib.rs,source.rs,document.rs}`；`crates/prisena-parquet/src/lib.rs`（只在需要概览来源变体时）与 M1 的测量测试；`test-data/mock/documents/`（只由录制测试产生）。
- **验收**：设计正确性：副本 Session 与“同一份字节作为本地文件打开”的结果相同（B-R19 的单元部分）；标签字段完整，不出现路径与秘密（B-R24 的单元部分）；M1 的结果表（性能，fixture）；Rust 三项检查、`bun run format-plugins:check`、`bun run build`。
- **可并行**：b、c、f。

### WP12f Host Open Copy 编排（波次 4 B 线；L，先拆 f0）

- **f0（S，先合入，解锁前端）**：只改 WebView wire（Rust 定义后运行 `bun run wire:write`）：`RemoteRootFacts.fileOpen`（`direct`、带 `limitBytes` 的 `copy`、`none`）；`BrowserSourceRequest.copy?: { limitBytes }`；`FormatJobProgressState::CopyingSource`；新失败码。行为暂不接入，`copy` 一律拒绝。
- **其余**：`open.rs` 让 SFTP/FTPS Root 的 `CurrentNameBinding` 进入副本分支并保留捕获授权（`SameObservedObject` 与没有 pin 时拒绝）；`accept_browser_source` 核对 `copy` 同意与当前上限；`dispatch_format_operation` 的预提交阶段（槽位预留 → `submitted` → 捕获与 `copyingSource` 进度 → 交付前复核 → 以 `captured_copy` scope 提交 Worker）；取消、撤销、Window 关闭与应用退出都停止捕获；Copy Again；Session 释放确认或 epoch 丢失时归还配额；focusOrOpen 的键加上捕获时的 size/mtime。
- **依赖**：a、d；b（SFTP 先通）；c 合入后注册第二个 transport。f0 只依赖 WP12-0。
- **拥有路径**：`workspace_browser/application/open.rs` 与新文件 `application/captured_open.rs`；`crates/prisena-core/src/host_api.rs` 与 `workspace_root.rs` 中的 `RemoteRootFacts`（f0）；`crates/prisena-core/src/host.rs`（Session 记录与配额释放钩子）；`src-tauri/src/host.rs`（accept 与 dispatch 的副本分支）；`src-tauri/src/job_events.rs`；生成的 `schemas/`、`src/generated/wire/` 与 `crates/prisena-schemas` 的注册。
- **验收**：设计正确性：B-R14、B-R15、B-R16（逻辑）、B-R18、B-R21、B-R26（逻辑），Job 事件顺序、迟到完成被拒、捕获期间不占 Worker 槽；全部前端与 Rust 检查（含 `bun run wire:check`）；native smoke：SFTP 容器上 Open Copy → Preview → SQL。
- **可并行**：f0 与 b、c 并行；f 的后半与 g 并行。
- **注意**：`src-tauri/src/host.rs` 与 WP-F 的先后、`workspace_root.rs` 与 WP14-2、WP-L 的分工按第 5.2 节处理；`open.rs` 以 WP11b 合入后的 main 为准（`state.remote_root`）。

### WP12g Explorer 与 Tab 前端（波次 4 B 线；M）

- **目标**：SFTP/FTPS Root 按 native 的 `fileOpen` 提供 **Open Copy**（行动作、上下文菜单、双击或 Enter、拖到 Pane），附大小与上限说明，超限时禁用并说明原因，目录不提供 Open；Root 摘要文案替换原来的 `…NoOpen`；Opening Tab 显示 `copyingSource` 进度与取消；File Tab 的访问标签为 “Copy · SFTP/FTPS”，Copy Again 替代 Open Latest；每个新失败码都有文案；Browser Mock fixture。
- **依赖**：f0（类型）；e（标签数据，可先用 fixture）；f（最终 smoke）。
- **拥有路径**：`src/components/explorer/storageBrowserRows.ts` 及其测试；Explorer 动作与上下文菜单中副本动作相关的部分；Opening/File Tab 的进度与动作文案；`src/i18n/en.ts` 的 `storageBrowser.copy.*`、`connections.sftp.*`、`connections.ftp.*` 前缀（FTPS 沿用现有的 `connections.ftp.` 命名空间），以及要替换的两个现有键 `storageBrowser.summary.sftpNoOpen`、`storageBrowser.summary.ftpsNoOpen`；`src/api/browserFixtures.ts`、`src/workbench/storageBrowserMock.ts`；`tests/` 中的新测试；CHANGELOG。
- **验收**：`bun run build`、`bun test tests`；浏览器展示 smoke（Browser Mock 只证明展示）；native 的 B-R23；system/light/dark、最小窗口、键盘、焦点与 ARIA。
- **可并行**：f 的后半、h。
- **注意**：文件行的 Open 只归本卡，WP14-3 不改它；`storageBrowserRows.ts`、`en.ts` 与 WP14-3、WP13-U、WP-F 同时有改动，按第 5.2 节的前缀规则拼接。

### WP12h 文档、安全与 owner 验收包（波次 4 B 线；S–M）

- **目标**：同步文档（ARCHITECTURE 的 SFTP、FTP 与 “Captured copies” 子节；PLUGINS；SFTP/FTPS Connections 新增 “Opening files”；CREDENTIAL_VAULT；SECURITY 的信任模型有范围例外、副本落盘与威胁表；PRODUCT_MAP、README 的限制、CHANGELOG）（ADR-0140 的状态前言已随 ADR-0242 加入）；在 `docs/LOCAL_ACCEPTANCE.md` 新增 owner smoke（B-R1、B-R2、B-R8、B-R14、B-R16、B-R19、B-R20、B-R23、B-R24、B-R26、B-R27，附容器脚本步骤）；汇总协议库证明与性能结果（M1–M6）的验证记录。
- **依赖**：b、c、e、f、g。
- **拥有路径**：上列文档中 WP12 相关的子节（各卡先改自己的子节，本卡整合）；`docs/research/` 下的 WP12 验证记录。
- **验收**：事实、命令与相对链接核对；`git diff --check`；区分已实现、Browser Mock、提议与延后。
- **可并行**：收尾，可与 g 的后半重叠。

### WP12-L SFTP 实时句柄 profile（不排期）

- **触发条件**（同时满足，见 ADR-0242 的 “Revisit when”）：有实测需求；owner 批准不必每个 Job 都登录的读取连接政策，或者调整尝试预算；range 通道已接入应用并完成资格化。满足后另立 ADR 与卡片；草案见研究文档第 12 节。

### WP13 总览（波次 4 C 线；ADR-0243）

D9 已决（[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)）：v1 不做任何索引，只保留驻留窗口；触发之后按阶梯实施。

- **现在做**：WP13-0、WP13-M，可选 WP13-U。
- **触发后做**：WP13-A 至 WP13-D，按阶梯分门槛（ADR-0243 第 2 条）：WP13-A、WP13-B 需要 T1 与 T4（T2 不适用于它们）；WP13-C 需要 T1–T4，其中 T2 指 A、B 不够；WP13-D 需要 T5、已有 WP13-C 与新 ADR。WP-P 结果发布时、owner 验收包完成时、WP-F 合入时，以及每条 T1 报告到达时，协调者在 #912 记录一次 go/no-go 并附数据链接；触发组的卡片在 go 之前不开工。
- **parity 例外**：按第 2 节补充（二），WP-P 测出新路径在任何来源上可达的条目少于旧路径，或者排序不如旧路径时，视为 T1 已满足，T4 中“WP-F 已合并”一项不再要求。这一点只适用于 WP13-A、WP13-C，它们门槛中的其余条件照常（WP13-A：T4 的其余条件；WP13-C：T2、T3 与 T4 的其余条件）。此时它们成为 WP-F 的前置候选，差距须在 WP-F 之前补齐或明确接受。

### WP13-0 范围落地与防误用回归（波次 4 C 线；现在；S）

- **目标**：在 D9 触发之前，代码和文档都不宣称具有索引、全局排序或整目录搜索的能力。
- **依赖**：无。
- **拥有路径**：ADR-0243、研究文档、`DESIGN_DECISION.md` 的索引、`docs/PRODUCT_MAP.md` 的后置一条和本计划的相关各节，随波次 4 的设计入库提交。本卡剩下两项：`docs/ARCHITECTURE.md` 的 Storage Browser 一节新增子节 “Large directories without an index”（各来源的可达范围与 UI 披露，标注依据为代码推断，待 WP13-M 实测）；`crates/prisena-core/src/workspace_browser/core_tests.rs` 新增 1 个测试。
- **交付**：回归测试 `index_projection_stays_refused_until_d9_triggers`：带 `sort: NameWithinQualifiedIndex` 的 observe 返回 `Refused{UnsupportedProjection}`；普通 observe 的 `navigation.mode == ResidentWindow`；`relocation` 属于 {RetainedOnly, Unavailable}。
- **验收**：B-I1（设计正确性）；`cargo fmt --all -- --check`、`cargo test -p prisena-core --locked workspace_browser::core_tests::index_projection_stays_refused_until_d9_triggers`、`cargo clippy --workspace --all-targets --locked -- -D warnings`；文档事实与链接核对、`git diff --check`。
- **可并行**：与 WP-P、WP12、WP14、HDFS 轨道并行。

### WP13-M 触发数据（波次 4 C 线；现在；S）

- **目标**：为 T1–T3 准备数据；只做测量，不改生产数值。
- **依赖**：在 WP-P 内进行；SFTP/FTPS 轮次需要容器时段。
- **拥有路径**：WP-P worktree 内新增的测量文件（不新增依赖）；`docs/research/storage-browser-performance-20261031.md` 中的 “D9 trigger data” 一节；WP-A0 run-sheet 中的一步。
- **交付**：
  1. 生产 `BrowserPolicy::proposed_v1` 下，loopback fake S3（1M key）的前向可达与请求数，以及翻页节奏的影响；
  2. Local 1M：测试专用策略把 `scan_entries` 提到 1M，测 getattrlistbulk 全遍历的耗时与字节；测 `ATTR_DIR_ENTRYCOUNT` 在大小写敏感与不敏感的 APFS 上是否可用、是否准确；
  3. SFTP/FTPS 1M 单次遍历：netem 注入 RTT 25、50、100 ms，记录耗时、请求数、网络字节，以及通用 Slice 在第几项停下（按代码推断，SFTP 约在 20 万项处被 2,000 批的上限截住）；
  4. 驻留 20,000 行时的实测字节/行；
  5. owner 验收包中的一步（WP-A0）：Local 与一个远程来源各打开一个不少于 100,000 项的目录，记录覆盖披露是否看得懂、是否阻碍工作流（T1 数据）。
- **验收**：结果表写入 WP-P 的记录，标明环境与证据类别（性能，测试环境；第 5 项为原生验收）；B-I2、B-I3。
- **注意**：第 2 项的上调只在测试策略里，不改 `policy.rs` 与 `driver/local/mod.rs` 的生产值；是否真正上调 Local scan 属于 WP13-A。

### WP13-U 顺序披露（波次 4 C 线；可选；S）

- **目标**：无全局序的来源（`navigation.comparator == noGlobalOrder`）列表不完整时，摘要补一条“按服务器返回的顺序显示，未排序”。这是 UI 文案，不需要 ADR，记一条 CHANGELOG。
- **依赖**：无（WP11b 已合入）。
- **拥有路径**：`storageBrowserRows.ts` 的摘要部分；`src/i18n/en.ts` 的 `storageBrowser.summary.sourceOrder`；`tests/workspace-browser-*.test.ts`；CHANGELOG。
- **验收**：`bun run build`、`bun test tests`；system/light/dark、最小窗口与键盘的浏览器视觉检查（Browser Mock 只证明展示）。
- **注意**：协调者可以删掉这张卡；现有披露已足以防止误判。

### WP13-A 有序源按需前向与 StartAfter 回看（波次 4 C 线；触发后；M）

- **触发**：有序源的 T1 与 T4；T2 不适用。parity 例外时 T1 视为满足，T4 不再要求 WP-F 已合并，T4 的其余条件照常。
- **目标**：不落盘地解除有序、可定位来源的前向与回看限制：未读驻留行达到阈值时，runner 在批次边界暂停（`Partial{restart_required:false}`，续列随观察转移）；S3 通用桶上已回收的窗口按 `SourceKeySeek` 用 StartAfter 重取（稀疏检查点不超过游标上限 1,024）；是否上调 Local 的 `scan_entries` 按 WP13-M 第 2 项的数据决定（D8 修订）；HDFS 不在本卡范围。
- **依赖**：触发；修改 Local scan 时还需要 D8 修订。不需要 CR。
- **拥有路径**：`workspace_browser/browser.rs`、`settle.rs`、`navigation.rs`、`delivery.rs`；`driver/s3/`；`policy.rs` 的新阈值一节；`core_tests.rs`、`sim/properties/coverage.rs`。
- **验收**：B-I4；B01（1M S3 key 前向翻到尾，驻留与 N 无关）、B07；Rust 三项检查；loopback 测量（请求数与访问的窗口数成正比）；S3 浏览的 native smoke。
- **可并行**：与 WP13-B 串行（共享核心文件）；与 WP12、WP14 并行，但 `browser.rs` 等与 WP14-2 的先后按第 5.2 节。

### WP13-B 流式查询：完整搜索、计数与 top-K（波次 4 C 线；触发后；L）

- **触发**：搜索或计数类的 T1 与 T4；T2 不适用，也不适用 parity 例外。
- **目标**：不落盘地回答整目录问题。B1 搜索（不需要 CR）：摄取时丢弃不匹配的行，`observed_entries` 仍计全部；RestartOnly 来源须在一个 Slice 内完成。B2 计数与 top-K（需要 CR）：`BrowserSort` 的 top-K 变体或 K，以及 `BrowserCoverage.reportedTotal` 及其 basis。
- **依赖**：触发；B2 占用一次 CR 通道。
- **拥有路径**：`browser.rs`、`projection.rs`、`reconcile.rs`；CR 只改契约文件与生成物；前端搜索入口与 `useStorageBrowser.ts` 的 query；`storageBrowser.search.*`；`tests/`。
- **验收**：B-I5；过滤摄取下覆盖与缺失判断的 sim 性质测试；SFTP/FTPS 容器测试（1M 项中 100 个匹配）；Rust 三项检查、`bun run wire:check`、`bun run build`、`bun test tests`、native smoke。
- **可并行**：与 WP13-A 串行；B2 的 CR 可以先行。

### WP13-C 有配额的内存索引（波次 4 C 线；触发后；L，分三段）

- **触发**：无序源的 T1（a/b）、T2（WP13-A、WP13-B 不够）、T3、T4。parity 例外时 T1 视为满足，T4 不再要求 WP-F 已合并，T2、T3 与 T4 的其余条件照常。
- **目标**：在 Local、SFTP、FTPS、S3 兼容端点上，经显式手势建立会话所有、有配额、不落盘的索引，支持对完整排序结果自由滚动、搜索与计数；边界见 ADR-0243 第 4 条。
  - **WP13-Ca，CR（S–M）**：`BrowserQuery.projection`（缺省 ResidentWindow）；`BrowserSort` 的大小、时间排序与 `descending`；`BrowserViewStatus.index`；`BrowserLimitReason::IndexCapacity`；HDFS 的拒绝原因；搜索语义写进契约。
  - **WP13-Cb，核心（L）**：新文件 `workspace_browser/index.rs`；增长之前向 scheduler 预留，每个索引与进程合计两级配额（提议：每个索引 128 MiB 且不超过 1M 行，进程 256 MiB，最多 1 个在构建）；索引构建 Slice 的 D8 增补（提议：300 s、16,384 次请求、512 MiB 源字节，以及足以覆盖目标目录的批次上限：SFTP 的一批不跨 READDIR 回复，1M 项至少约需 10,000 批）；生命周期钩子；HDFS 拒绝；vault 锁定时暂停重建。
  - **WP13-Cc，前端（M）**：索引视图与实时列表切换；状态行与部分索引的披露（`storageBrowser.index.*`）。
- **依赖**：触发；WP13-Cb 依赖 WP13-Ca；WP13-Cc 依赖 WP13-Ca 的生成类型，可与 WP13-Cb 并行。分段名用 Ca/Cb/Cc，以免与 HDFS 的 Stage C1/C2 混淆。
- **拥有路径**：WP13-Ca 只改契约；WP13-Cb：`index.rs`、`browser.rs`、`projection.rs`、`policy.rs` 的索引一节、`application/`、各 `driver/<source>/` 的构建 Slice 换算；WP13-Cc：`src/workbench/`、`src/components/explorer/`、`en.ts`、`tests/`；文档：ARCHITECTURE、PRODUCT_MAP、SECURITY 中关于内存的一句、CHANGELOG。
- **验收**：B-I6 至 B-I11；B01（索引模式）、B17；全部自动检查、native smoke、light/dark 与最小窗口。
- **可并行**：WP13-Cc 与 WP13-Cb 并行；与 WP13-A、WP13-B 共享核心文件，串行或在集成分支上一起验证。

### WP13-D 磁盘溢出（波次 4 C 线；触发后；L；需新 ADR）

- **触发**：T5，即 WP13-C 上线之后，实测需求超过 D8 的每 Root 与进程预留所能支撑的内存配额；不适用 parity 例外。
- **目标**：按 ADR-0243 第 5 条的底线落盘：D0 原型比较现有 pin 的 SQLCipher 与“手写格式加 AEAD”；D1 实现进程私有的 0700 临时目录与启动扫除、加密、配额、清理与代次切换。
- **依赖**：T5；WP13-C 已上线；新 ADR。
- **拥有路径**：新 crate 或新模块、`scripts/check-host-graph.sh`、`Cargo.toml`（新增依赖边）、`Cargo.lock`（不应新增包）、SECURITY 与 ARCHITECTURE 中的落盘说明。
- **验收**：B-I12；依赖与 lockfile 检查；vault 与 native 集成门（ADR-0152 的 pin 政策）；原生验收与性能测量。
- **可并行**：否；同一时间只能有一个修改 `Cargo.lock` 的 PR。

### WP14 总览（波次 4 D 线；ADR-0244）

D11 已决（[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)）：在 S3、SFTP、FTPS 上只做零请求的被动布局提示；不做远程表 Open、远程 marker 探测、目录或表的副本，也不接入 Catalog；未来的 Catalog 须满足 ADR-0244 的 Catalog 准入条件 C1–C6（与 HDFS 的 Stage C1/C2 无关）。

- **顺序**：WP14-0（随波次 4 的设计入库提交）→ WP14-1 → WP14-2 与 WP14-3 并行 → WP14-4。构建型 Agent 最多同时 2 个（WP14-2、WP14-3）。
- **不立卡片的事项**（ADR-0244 的范围决定）：
  - 主动远程 marker 探测：延后到某个表插件对该来源获得远程目录 Open 权限，属于表格式计划的范围变化；
  - 远程表 Open：属于各表格式计划；
  - “下载为本地副本再 Open”：不做；ADR-0242 的文件捕获通过 native 验收、且 owner 要求“下载文件夹”时，另立目录捕获 ADR；
  - Catalog（HMS、Glue、Iceberg REST、Unity）：不做；未来须满足 Catalog 准入条件 C1–C6；
  - HDFS 上的被动提示：v1 不做（ADR-0245 D-H16），等 HDFS 有远程表 Open 之后再议。

### WP14-0 ADR-0244 与范围文档（波次 4 D 线；文档；S）

- **目标**：落地 ADR-0244，并在拥有范围的文档里记录 D11 结论；不描述尚未实现的行为。
- **拥有路径**：ADR-0244；`DESIGN_DECISION.md` 的 Storage Browser 行与 ADR 列表；`docs/PRODUCT_MAP.md` 的 “Deferred work and limits”；`CHANGELOG.md`。
- **交付**：随波次 4 的设计入库一起提交。
- **验收**：事实与相对链接核对；`git diff --check`。

### WP14-1 契约变更请求：`BrowserViewStatus.layoutHint`（波次 4 D 线；契约 owner；S）

- **目标**：按第 5.2 节提交一个只改契约的小 PR：新增可选字段 `layoutHint: Option<BrowserLayoutHint>`，其中 `BrowserLayoutHint { formats: Vec<BrowserFormatCandidate> }` 的长度为 1..=`MAX_BROWSER_CANDIDATES`，formatId 唯一并排序；缺省表示没有提示。文档注释写明：它不是识别候选，不是 Open 的输入，callability 由 native 给出。
- **依赖**：WP14-0；WP11b 已合入。
- **拥有路径**：`workspace_browser/wire.rs`；所有构造 `BrowserViewStatus` 的 Rust 位置机械补 `None`；core 构造函数里的长度、唯一性与排序检查；生成的 `schemas/*.schema.json`、`src/generated/wire/*`；wire 测试。
- **验收**：Rust 三项检查、`bun run wire:check`、`bun run build`、`bun test tests`；行为不变，不需要 native smoke。证据：设计正确性。
- **可并行**：占用 CR 通道（第 5.2 节），同期不开其他 CR。

### WP14-2 native 被动布局提示（波次 4 D 线；M）

- **目标**：在 S3、SFTP、FTPS 的观察中，按 ADR-0244 第 2–6 条计算并发布 `layoutHint`：零请求，只报阳性，保留歧义，窗口回收不撤回，观察到撤下才撤回；callability 由 native 计算。
- **依赖**：WP14-1；与 WP13 在移除路径上串行。
- **拥有路径**：`crates/prisena-format-plugin-host/src/recognition.rs`（新增访问器，例如 `directory_layout_rules()`，与识别共用 `rule_version`）；`crates/prisena-core/src/workspace_root.rs` 中只改 `RemoteRecognition`；`src-tauri/src/format_plugin_runtime.rs` 的 `remote_recognition()`；新文件 `workspace_browser/browser/layout.rs`；`browser.rs`（设置器、状态字段与作废）；`reconcile.rs`、`projection.rs` 中只加一个“判定移除原因的当下”的钩子；`application/recognition.rs`（把布局规则交给 S3、SFTP、FTPS 引擎，不改 `next_recognition` 与行级识别）；文档：ARCHITECTURE 子节 “Remote layout hints (WP14, ADR-0244)”、PLUGINS 的 Recognition 一段、CHANGELOG。
- **验收**：设计正确性：B-M1 的核心层、B-M2 至 B-M7、B-M9、B-M10；性能：S3 HTTP fake 在空规则与真实规则下请求数相同，用 `--features storage-browser-measurements` 跑 WP7 的对照，首窗不回退；Rust 三项检查。native smoke、容器端到端与 owner 验收由 WP14-4 执行。
- **可并行**：与 WP14-3 并行。
- **注意**：`browser.rs`、`reconcile.rs`、`projection.rs` 与触发后的 WP13、WP-L 冲突；`workspace_root.rs` 与 WP12f0、WP-F、WP-L 冲突；`application/recognition.rs` 归本卡（第 5.2 节）。

### WP14-3 Explorer 呈现（波次 4 D 线；S）

- **目标**：在已展开的远程目录节点上，以及 Mount 根即表根时的 Root 标题上，呈现 `layoutHint`；说明文字如实写“远程表读取不可用”，并按 callability 措辞；不提供任何 Open 入口（双击和 Enter 只展开或折叠，上下文菜单没有 Open）；歧义时列出全部格式；不显示“非表”状态，也不显示 spinner。
- **依赖**：WP14-1 的生成类型。
- **拥有路径**：`storageBrowserRows.ts`（提示事实，并计入 aria 描述）；`StorageBrowserTree.tsx`（节点上的次要标记，用 `formatIcon(formatId)`，歧义时用中性标记；不改 `openable` 的现有判定）；`src/styles/explorer.css`（语义 token，不新增 Semantic Mark）；`en.ts` 的 `storageBrowser.layout.*`；`src/workbench/storageBrowserMock.ts` 的展示 fixture；`tests/workspace-browser-layout-hint.test.ts(x)`；CHANGELOG。
- **验收**：B-M8：Bun 测试覆盖无 Open、歧义文案、折叠后消失、键盘与 aria；`bun run build`、`bun test tests`；system/light/dark、最小窗口与键盘焦点的浏览器视觉检查（Browser Mock 只证明展示）。
- **可并行**：与 WP14-2 并行。
- **注意**：`storageBrowserRows.ts`、`StorageBrowserTree.tsx`、`en.ts` 与 WP12g、WP13-U、WP-F 共享，按第 5.2 节；文件行的 Open 归 WP12g。

### WP14-4 验收包：协议 fixture、请求计数、owner 原生步骤（波次 4 D 线；S）

- **目标**：产出协议库证明、性能证据与 owner 原生验收步骤。
- **依赖**：WP14-2、WP14-3；容器时段由协调者排他安排。
- **拥有路径**：`spikes/storage-browser-sftp/`、`spikes/storage-browser-ftp/` 的 fixture 树（`t/_delta_log/`、`t/metadata/`、`t/schema/`、`t/.hoodie/`、指向目录的 symlink `s/_delta_log`、`u/_DELTA_LOG/`）；`driver/sftp/harness.rs`、`driver/ftp/harness.rs` 中只加断言；S3 fake 端点上的请求计数测试；`docs/LOCAL_ACCEPTANCE.md` 新增 “Storage Browser WP14 — remote layout hints — owner smoke pending” 一节。
- **验收**：
  - 协议库证明：B-M1、B-M2、B-M6 在 OpenSSH、Pure-FTPd、ProFTPD 容器上端到端通过，Driver 交付的种类与原始名正确。vsftpd 没有 MLSD，按 ADR-0236 不可浏览，只能作为“没有列举就没有提示”的负例；
  - 性能：B-M1 的零额外请求（S3 HTTP 计数与 SFTP/FTPS 服务端计数）；B-M9 的首窗与 publish 耗时对照；
  - 原生验收（owner）：在 S3、SFTP、FTPS 的 Mount 上，展开含 `_delta_log/` 的目录看到提示与“不可用”说明；没有 Open 入口；折叠后提示消失；歧义目录列出两个格式；Mount 根即表根时 Root 标题显示提示；Local Root 的行级识别与 Open 不变（B-M7 的原生部分）；覆盖 system/light/dark 与最小窗口。这是证据，不是决定；
  - 静态检查 B-K1：仓库里没有 Catalog 的 Connection 变体、settings 版本、vault envelope、命令、依赖或网络端点；`cargo tree` 与 settings union 不变（设计正确性）。
- **可并行**：与 WP12、WP13 的实现卡片并行，容器时段除外。

### HDFS 轨道总览（波次 4 E 线；ADR-0245）

HDFS 轨道的开放政策已决（[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md)，D-H1 至 D-H16）。Stage C 拆为 Host 侧的 C1 与 Reader 侧的 C2：Host 角色（Check 与浏览）在 C1 满足后激活，Reader 角色在 C2 与 Stage D 的相关部分满足后激活。设计依据见 [HDFS 浏览与打开路径调研](hdfs-browse-and-open-path-20261031.md)；验收编号 B-HD* 与测试目录 T-N* 见其第 6、10 节。

- **WP-H2 = HD-1…HD-6**：前置 HD-0、HD-8；HD-9 可选；HD-7 在 WP-H2 native 验收之后。
- **WP-H3 = HD-10…HD-16**：Stage F，含 Reader 侧的 C2。

| 卡片 | 段 | 依赖 | 规模 | 可并行 | 主要共享文件冲突 |
| --- | --- | --- | --- | --- | --- |
| HD-0 决策与文档对齐 | 前置 | 无 | S | 全部 | `DESIGN_DECISION.md`、`CHANGELOG.md`（只追加） |
| HD-1 Host 获取启用（Stage C1） | WP-H2 | HD-0 | M | HD-2、HD-4、HD-8、HD-11 | 无（HDFS 自有路径） |
| HD-2 NN/KDC 防御性一致性测试 | WP-H2 | HD-0 | M | 全部 | 无 |
| HD-3 HDFS Connection Check 端到端（Stage C1） | WP-H2 | HD-1；WP11b 已合入；验收需要 HD-8 | M | HD-5、HD-10、HD-11 | WP-L |
| HD-4 NN 叶子失败原因拆分 | WP-H2 | 无 | S | 全部 | 无 |
| HD-5 浏览 Runtime | WP-H2 | HD-1、HD-4 | L | HD-3、HD-11 | 无（只改 HDFS 路径） |
| HD-6 WP-H2 接线与 UI | WP-H2 | HD-2、HD-3、HD-5；WP11b 已合入；验收需要 HD-8 | L | HD-10、HD-11、HD-12 | WP12、WP-F、WP-L、契约 CR |
| HD-7 HDFS 自动校准（D3） | WP-H2 后续 | HD-6 | S | HD-12、HD-13 | WP-P（`policy.rs`） |
| HD-8 HDFS 应用验收 fixture | WP-H2/H3 | 无 | M | 全部 | 无（Docker 由协调者排期） |
| HD-9 有界主机名解析（可选） | WP-H2 可选 | HD-1 | S | HD-3、HD-11 | `hdfs_access`（与 HD-5、HD-10 串行） |
| HD-10 getLocatedFileInfo 与 Host 准备观察 | WP-H3 | HD-4、HD-5 | M | HD-6、HD-11 | `Cargo.lock` |
| HD-11 DN 传输 crate | WP-H3 | HD-0；可与 HD-2 同时开工，在 HD-2 之后合入 | L | WP-H2 线 | `Cargo.lock`、根 `Cargo.toml` |
| HD-12 Reader producer | WP-H3 | HD-10、HD-11 | L | HD-6、HD-7 | WP12d（Worker runtime、proto） |
| HD-13 Host Reader 编排与 Worker 准入 | WP-H3 | HD-12 | L | HD-7 | WP12d、`prisena-format-plugin-host` |
| HD-14 Parquet Reader 后端与 `readerRange` 声明 | WP-H3 | HD-13；自带声明 schema v12，排在 WP12d 的 v11 之后 | M | — | WP12d/WP12e（schema、Parquet `source.rs`） |
| HD-15 WP-H3 Open As 与 Activation | WP-H3 | HD-6、HD-14 | M | — | WP12（`open.rs`、Explorer）、WP14（识别） |
| HD-16 Stage F 验收包与读取侧防御性测试 | WP-H3 | HD-15、HD-13 | M | — | 无 |

- **关键路径**：WP-H2 为 HD-0 → HD-1 → HD-5 → HD-6，HD-3 与 HD-5 并行；WP-H3 为 HD-10（可与 HD-6 并行）→ HD-12 → HD-13 → HD-14 → HD-15 → HD-16，HD-11 一开始就可以做。
- **规模**：WP-H2 线共 9 个 PR，即 HD-0 至 HD-8，其中 HD-7 在 WP-H2 native 验收之后；另有可选的 HD-9。WP-H3 共 7 个 PR（HD-10 至 HD-16）。合计 16 个，加上可选的 HD-9 为 17 个。Agent 时间合计约 20–28 天，这是推断，HD-1、HD-5 完成后按实际节奏校准。
- **第一批构建型卡片**：HD-4、HD-2、HD-11 可以同时开工，只碰 HDFS crate；它们都改 `prisena-hdfs-nn`，按 HD-2 → HD-4 → HD-11 的顺序合入并 rebase；HD-0、HD-8 不需要 Cargo 构建。名额受第 3.1 节约 3 个构建型 Agent 的上限与磁盘约束。
- **HDFS 线内部检查点**：
  - CP-H0：HD-0 合入；协调者已按 D-H10 更新 #760、#804、#850、#813、#814、#788。证据：设计正确性。
  - CP-H1：HD-1、HD-2、HD-4 合入；T-N1–T-N3 通过；provider 的源码检查已记录。证据：设计正确性。
  - CP-H2：HD-3、HD-5、HD-6 合入；协调者在 HD-8 上跑完 T-N4 与 B-HD13 的观察脚本；owner 完成 WP-H2 native 清单与测试 vault 的正向验收。证据：协议库证明、原生验收、性能（B-HD19）。
  - CP-H2b：HD-7 合入；owner 补做 B-HD10。证据：原生验收。
  - CP-H3：HD-10…HD-16 合入；协调者在 `read` 配置上跑完 B-HD31、B-HD39；owner 完成 Stage F native 清单。证据：协议库证明、原生验收、性能（B-HD44）。
- **owner 的证据动作**（不是决定）：准备隔离的测试 vault，完成 keytab 正向导入、替换、vault 读取与重启验收；执行 WP-H2 清单（B-HD1、B-HD6–B-HD8、B-HD11、B-HD13–B-HD18、B-HD20，HD-7 之后加 B-HD10）；执行 WP-H3 清单（B-HD33–B-HD35、B-HD37–B-HD41、B-HD43）。
- **issue 整理**（ADR-0245 D-H10；协调者在合并后执行，本计划只列清单）：
  - [#760](https://github.com/prisena/prisena/issues/760)：以 ADR-0245 加研究文档第 5 节（路径）、第 6 节（负向测试设计）、第 10 节（B-HD 验收与证据类别）作为结论，停止条件见第 12 节；仓库没有 CI 的惯例不变；
  - [#804](https://github.com/prisena/prisena/issues/804)：重定为“纯 Rust provider 的 NN/DN GSS 负向一致性”，出口为 T-N1、T-N4、T-N5；MIT 部分标为被 ADR-0232 取代；
  - [#850](https://github.com/prisena/prisena/issues/850)：注明已被 ADR-0232、#856、#874 采纳，然后关闭；
  - [#814](https://github.com/prisena/prisena/issues/814)：出口改为 C1 的各项，即 B-HD1–B-HD5、B-HD15、B-HD16、B-HD20；
  - [#813](https://github.com/prisena/prisena/issues/813)：出口改为 C2，即 B-HD33–B-HD36、B-HD41；
  - [#788](https://github.com/prisena/prisena/issues/788)：出口改为 HD-10、HD-12、HD-16 与 B-HD30、B-HD39。
- **不排卡，只有估计**：Stage G（Preview、Introspect、Page detail 与 bytes 接到 Reader 后端）、Stage H（单文件只读 SQL）、Stage I（发行 cohort）；#826 的 operator 部署资格（重启、滚动升级、多 DN）；HA、EC、KMS、Intel。

### HD-0 决策与文档对齐（波次 4 E 线；前置；文档；S）

- **目标**：把 D-H1…D-H16 写进 ADR-0245，并按这些决定改写 HDFS 的 owning 文档。既有 ADR 的正文不改。
- **已随波次 4 的设计入库提交**：ADR-0245；ADR-0224 至 ADR-0228 的状态前言；研究文档；`docs/HDFS_IMPLEMENTATION_PLAN.md` 中 Stage C 的 C1/C2 拆分与按角色的激活前置清单；本计划的 HD 卡与 issue 整理清单；`DESIGN_DECISION.md`、`docs/PRODUCT_MAP.md`、`CHANGELOG.md`。
- **本卡剩下的**：`docs/HDFS_REMOTE_READING.md`（Host 的 `getFileInfo` 白名单 D-H3、Host 观察用 `needBlockToken=false` D-H12、v1 的续列规则 D-H4）；`docs/HDFS_CONNECTIONS.md`（D3 数值、AuthPaused、KDC 切换、DNS、legacy 路径：D-H5、D-H6、D-H7、D-H11）；`docs/HDFS_READER.md`、`docs/HDFS_ACCOUNTING.md`（partition 的开放判据与残余风险，D-H2）；`docs/HDFS_CONTROLLED_DATANODE.md`（D-H14）；HDFS 实现计划的合入提交清单。
- **依赖**：无。
- **验收**：事实与链接正确；`git diff --check`；ADR 的写法符合 [domain 指南](../agents/domain.md)。证据：设计正确性。
- **可并行**：全部。issue 的整理（D-H10）由协调者在合并后按本节总览的清单在 GitHub 上执行。

### HD-1 Host 获取启用（波次 4 E 线；WP-H2，Stage C1；M）

- **目标**：让现有的 Host 获取组合可以启动，并具备正确的失败与预算语义；不接任何应用入口，入口由 HD-3、HD-5 接。
- **交付**：
  - `DriverTaskQualification` 的构造器，输入只来自构建期 pin 与现有的 Layout 探针（D-H2）；`HdfsProcessDriver::start` 可以被 Host 调用；
  - KDC 切换（D-H7）；
  - 每 Binding 的 KDC 预算与 `AuthPaused`（D-H5），给 HD-3、HD-5 提供“查询”和“扣减”两个 API；
  - 有界失败分类：网络、认证、环境与策略、保护、权限、来源、上限、凭证不可用、撤销、取消；不带对端文本或密钥；
  - T-N3 测试：supervisor 队列满时拒绝第 33 个；Check 期间 Revision 变化时发布被拒；vault 锁定时 KDC mock 收到 0 字节；两个身份并发；注入的 panic 让操作失败、任务被 join；在每个 await 点取消；账本、任务、付费回到基线；
  - provider 证据：运行 `third_party/krb5/verify-source.py`，以及 `third_party/krb5/checks` 与 `crates/prisena-hdfs-auth/checks` 的 locked 检查；provider 的原始测试不能在已有 lock 下离线解析时，如实记为 unrun。
- **依赖**：HD-0。
- **拥有路径**：`crates/prisena-core/src/connection_registry/hdfs_access.rs` 与 `hdfs_access/**`；仅为测试钩子可以动 `crates/prisena-core/src/hdfs_account.rs`；`docs/HDFS_ACCOUNTING.md` 的残余风险一段。
- **验收**：B-HD5、B-HD20 的单元部分（设计正确性）；`cargo fmt --all -- --check`、`cargo test -p prisena-core --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`；PR 结尾跑全量 `cargo test --workspace --locked`。
- **可并行**：HD-2、HD-4、HD-8、HD-11。
- **注意**：`hdfs_access` 之后依次由 HD-9、HD-5、HD-10、HD-13 使用，必须串行；不改任何上限，不新增依赖，不接应用入口。

### HD-2 NN/KDC 防御性一致性测试（波次 4 E 线；WP-H2，C1；M）

- **brief 第一段（固定写法）**：“本任务为 Prisena 自己的 HDFS 客户端增加防御性单元测试：确认它拒绝测试替身产生的畸形或被改动的输入。所有密钥都是测试内生成的虚构值；不访问任何外部主机；不使用真实凭证。”
- **目标**：实现研究文档第 6 节的 T-N1（RFC 4752 机制）与 T-N2（AS/TGS 结果的接纳），满足 ADR-0224 与 ADR-0225 对 NN 链路与 KDC 的负向要求（D-H8、D-H9）。
- **交付**：表驱动用例，命名为 `refuses_*`，文档注释写明对应的 ADR 条款；每个用例断言 typed 拒绝、相位进入 `Terminal`、不交出字节、只尝试一次、回到基线、诊断中不含密钥。如果不改生产随机源就无法构造合法的 AS-REP，改由 HD-8 fixture 上 T-N4 的“错误 keytab”用例覆盖，并在 PR 中如实标注。
- **依赖**：HD-0。
- **拥有路径**：`crates/prisena-hdfs-nn/src/mechanism.rs` 只加 `#[cfg(test)]` 模块（新文件如 `src/mechanism_tests.rs`）；`crates/prisena-hdfs-auth/src/` 新增 `#[cfg(test)]` 模块与测试用 `HostIo`；测试暴露出的真实缺陷可以做最小的生产修复，每个修复单独提交并写明原因。
- **验收**：B-HD3、B-HD4（设计正确性）；`cargo test -p prisena-hdfs-nn -p prisena-hdfs-auth --locked`、clippy、fmt；独立评审确认没有网络代理、没有 fuzzer、没有引用 2026-10-27 的旧草稿，措辞是防御性的。
- **可并行**：全部。
- **注意**：`prisena-hdfs-nn` 按 HD-2 → HD-4 → HD-11 的顺序 rebase。若被平台中止：停止，记录被中止的确切用例，不改写、不重试，交协调者按 D-H9 裁定。

### HD-3 HDFS Connection Check 端到端（波次 4 E 线；WP-H2，Stage C1；M）

- **目标**：在 opt-in 路径上，让 HDFS 的 Check Connection 真正执行 ADR-0227 规定的 Host 获取加 NN 双向 GSS/auth-conf，并如实展示协议事实。
- **交付**：
  - Rust 定义的 `HdfsConnectionCheckResponse`：结果或失败类别（来自 HD-1）；应答的 KDC 序号、realm、客户端主体、NN SPN、会话密钥 enctype（20）与长度（32）、acceptor subkey、选中 auth-conf、AP-REP 已校验；票据到期时间、耗时、Revision 回显。只含非秘密事实（D-H8），文案写明只证明 NN 的认证与保护，不代表目录、DataNode 或整个集群可用；
  - UI：opt-in 路径上 HDFS 不再强制显示 unchecked，Check 可用，展示证明事实；`AuthPaused` 时提示锁定风险并显示限速；
  - legacy 路径不变（D-H11）；Browser Mock 只用于展示。
- **依赖**：HD-1；WP11b 已合入（已满足）；native 验收与协议库验收需要 HD-8 的 fixture。
- **拥有路径**：`src-tauri/src/connection_runtime.rs` 的 HDFS Check 分支；`crates/prisena-core/src/connection_registry.rs` 只改 HDFS 的 Check 路由；`crates/prisena-core/src/host_api.rs` 的新 wire 根类型；`crates/prisena-schemas/src/registry.rs`、`schemas/`、`src/generated/wire/`；`src/components/connections/` 的 HDFS 部分（`ConnectionsSidebar.tsx`、新文件 `HdfsCheckResult.tsx`、`connectionCheckNotice.ts`）；`src/api/{index,decode,types,browserFixtures}.ts` 的 HDFS 部分；`src/i18n/en.ts` 的 `connections.hdfs.` 前缀；`docs/HDFS_CONNECTIONS.md` 的状态、CHANGELOG。
- **验收**：原生（owner，HD-8 fixture）B-HD1、B-HD17、B-HD18；协议库证明（协调者，HD-8 的负向配置）B-HD2；全部 Rust 与前端检查、`bun run wire:check`；按 LOCAL_ACCEPTANCE 做 native smoke；system/light/dark、最小窗口、键盘。
- **可并行**：HD-5、HD-10、HD-11。
- **注意**：全量构建的 target 可达约 100 GB；与 WP-L 串行（第 5.2 节）。

### HD-4 NN 叶子失败原因拆分（波次 4 E 线；WP-H2，Stage E；S）

- **目标**：实现 D-H4 第 3 条，让 Driver 能区分 B26 的四种情形并给出精确的 Limit 原因；同时提供有界的测试构造器，以便日后去掉 ignored 的产物 fixture。
- **交付**：区分目录被文件替换（空名 status）、`UnresolvedPath`/`UnresolvedLink`、非法子名（空名、斜杠、控制字符、`.`、`..`）、深度或长度超限、`getFileInfo` 返回的 Unsupported 类型；`Limit` 带原因（计数、帧与 protobuf、连接额度、保留配额）；`nn_failure` 的映射与测试随之更新。
- **依赖**：无（HD-0 先合入更好）。
- **拥有路径**：`crates/prisena-hdfs-nn/src/{lib.rs,listing.rs,transport.rs}`；`crates/prisena-hdfs-nn/Cargo.toml` 中可选的 `test-support` feature（不新增依赖）；`workspace_browser/driver/hdfs/{policy.rs,tests*}`；`docs/ARCHITECTURE.md` HDFS 子节中关于叶子原因的一段。
- **验收**：B-HD8（B26）的单元部分（设计正确性）；`cargo test -p prisena-hdfs-nn -p prisena-core --locked`、clippy、fmt。
- **可并行**：全部。
- **注意**：`prisena-hdfs-nn` 按 HD-2 → HD-4 → HD-11/HD-10 的顺序。

### HD-5 浏览 Runtime（波次 4 E 线；WP-H2，Stage E；L）

- **目标**：为 WP-H1 Driver 提供生产实现的 `Runtime` 与 `NameNode`，并补上 `hdfs_account` 的浏览器预留适配器；不接应用入口，由 HD-6 接。
- **交付**：
  - actor 任务：持有配置、Control 与 Funding，在任务内部构造 `NnClient`；用有界的 typed 命令交换 `Directory`、`ServerCursor` 与 `LeafListing`；停止时唤醒同一个 Control；退役时 close 并 join，或者把真实 owner 交给 quarantine；
  - `acquire`：vault 读 hold → 只为 NN 做 AS/TGS → 按 HD-1 的预算扣减 → 带 DiscoveryScope 的 `NnClient::connect`；`max_calls` 截到 Slice 的剩余额度；
  - `open_directory` 用 `getFileInfo`（D-H3），`list` 用 `list_first`/`continue_listing`；
  - `hdfs_account`：每个 Root generation 调一次 `begin_root`，每个 Slice 调一次 `begin_discovery_operation`；预留适配器让后台最多占 1 条 NN 通道且不占最后一条，Activation、准备与 Reader 优先。
- **依赖**：HD-1、HD-4。
- **拥有路径**：`workspace_browser/driver/hdfs/` 的新文件 `runtime.rs`；`connection_registry/hdfs_access/`（把获取代码抽成 Check 与发现共用，与 HD-1 串行）；`crates/prisena-core/src/hdfs_account.rs`；`docs/ARCHITECTURE.md` 的 HDFS 子节。**不改** `scheduler.rs`、`browser.rs`，它们的 HDFS 分支放在 HD-6。
- **验收**：WP-H1 的 mock 测试全部通过；新的 runtime 测试覆盖 B-HD9（B27）以及取消、退役与账本基线（设计正确性）；一个 `#[ignore]` 测试从 macOS 列出 HD-8 fixture 的种子目录，覆盖 B-HD7 的协议层面（协议库证明，由协调者在 Claude 命令沙箱之外运行）；`cargo test -p prisena-core --locked`、clippy，PR 结尾跑全量。
- **可并行**：HD-3、HD-11、HD-2。
- **注意**：`hdfs_access`、`hdfs_account` 是 HDFS 线内部共享的文件，与 HD-1、HD-9、HD-10、HD-13 串行。

### HD-6 WP-H2 接线与 UI（波次 4 E 线；WP-H2，Stage E 合并点；L）

- **目标**：把 HD-5 的 Runtime 接进存储浏览器，实现 Mounted Root Check、`open_mounted_root` 的 HDFS 分支、HDFS 的 D4 重绑定、D3 的“仅显式与手动”、Explorer 的 HDFS 状态与摘要，从而在 opt-in 路径上启用 HDFS 浏览。
- **交付**：
  - typed 的 `HdfsMountedRootCheckResponse`：目录、不是目录、不存在、symlink 被拒、无权限、不支持；第一页的条目数；依据标为 `ServerReported`；只调用 `getFileInfo` 加一批 `getListing`；
  - Explorer 摘要，例如“每次刷新都重新进行 Kerberos 认证 · 列表为 NameNode 报告的内容 · 暂不能打开文件”；超过 5,000 条时标注覆盖受限（D-H4）；
  - 需要新的 HDFS 披露原因（`BrowserQualificationReason`）时，向契约 owner 提 CR，预计 1–2 个枚举值；
  - HDFS 保持 `ExplicitAndManualOnly`，自动校准在 HD-7。
- **依赖**：HD-2（C1 的负向测试已合入，满足 D-H1 的 C1 激活前置）、HD-3、HD-5；WP11b 已合入（已满足）；native 验收需要 HD-8 的 fixture。
- **拥有路径**：`workspace_browser/application/` 的新文件 `hdfs_source.rs`、`source.rs` 中现有的 HDFS 拒绝、`application.rs` 的最小改动；`workspace_browser/{scheduler.rs,browser.rs}` 的 HDFS 预算分支（D-H5：凭证获取改为查询 HD-1 的 Host 预算，请求速率与公平性仍以 `authentication=false` 走 `admit_rate`）；`src-tauri/src/{remote_roots.rs,host.rs,lib.rs}` 的 HDFS 部分；`crates/prisena-core/src/{host_api.rs,connection_registry.rs}` 的 HDFS 挂载获取；生成的 schema 与 wire；前端 `src/components/connections/`、`src/components/explorer/`、`src/workbench/useStorageBrowser.ts` 的 HDFS 部分；`src/i18n/en.ts` 的 `storageBrowser.hdfs.`、`connections.hdfs.` 前缀；文档：ARCHITECTURE（HDFS 子节）、HDFS_CONNECTIONS、PRODUCT_MAP、README 的限制、SECURITY（KDC 暴露、锁定风险、凭证驻留）、CHANGELOG、LOCAL_ACCEPTANCE（HDFS 节，正文取自 HD-8 的草稿）。
- **验收**：原生（owner，HD-8 的 `browse` 配置）B-HD6、B-HD7、B-HD8、B-HD11、B-HD13–B-HD18、B-HD20；设计正确性：参照 `sftp_source/tests.rs` 的 `hdfs_source` 测试、B-HD12；性能：B-HD19；全部 Rust 与前端检查、`bun run wire:check`、native smoke，以及 light/dark、最小窗口、键盘。
- **可并行**：HD-10、HD-11、HD-12。
- **注意**：与 WP12（`open.rs`、`source.rs`、Explorer）、WP-F（默认开关）、WP-L（`remote_roots.rs`）冲突，按第 5.2 节处理；契约 CR 占用 CR 通道。

### HD-7 HDFS 自动校准（波次 4 E 线；WP-H2 后续，D3；S）

- **目标**：按 D-H5 把 HDFS 切到 `BudgetedWhileActivated`：可见目录 300 s、展开目录 900 s，不做后台类校准；权限暂停后每 900 s 复查一次；恢复从下限开始指数退避，上限 30 min；自动预算每 Binding 每 60 s 1 次，计在前台的 12 次之内；修复 `driver/hdfs/policy.rs` 把自动间隔取成 `rate_interval`（1 s）的缺陷。
- **依赖**：HD-6；建议在 WP-H2 native 验收通过之后合入。
- **拥有路径**：`workspace_browser/policy.rs` 新增的 HDFS 一节（与 SFTP 一节同形）；`workspace_browser/driver/hdfs/policy.rs`；`application/hdfs_source.rs` 的模式切换；`src/i18n/en.ts`；`docs/HDFS_CONNECTIONS.md`、`docs/ARCHITECTURE.md`。
- **验收**：B-HD10（B28）的 mock 测试，加上 owner 的 native 验收（KDC 日志计数）；B-HD20 的自动部分：单元测试断言自动间隔为 60 s、没有后台校准、认证暂停后不再自动尝试；fmt、test、clippy。
- **可并行**：HD-12、HD-13。
- **注意**：`policy.rs` 与 WP-P 的数值修订冲突，只在 HDFS 一节内改动。

### HD-8 HDFS 应用验收 fixture（波次 4 E 线；WP-H2/H3；M）

- **目标**：按 D-H15 给 macOS 原生 App 提供一个可达、可观察、可清理的自有 Hadoop 3.5.0 加 KDC fixture，并起草 owner 的验收清单。
- **交付**：
  - 镜像：已缓存的 `prisena-hdfs-proof:20261026-k761`，以摘要 `e888589115c8` 为准（HD-8 分支 `sb/hd8-hdfs-acceptance-fixture` 的验证记录给出完整摘要 `sha256:e888589115c85d741614a65db833d4730300023dac61e0d4b1ff925de5fff775`）；不下载新镜像，不新增依赖。镜像中的 KDC 版本没有可核对的记录，不作陈述；
  - 两个配置：`browse`（KDC、NN、普通 DN；只发布 `127.0.0.1:18088/tcp` 与 `127.0.0.1:18020`）；`read`（在 `browse` 之上加受控 DN overlay 与 GSS 监听，另发布 `127.0.0.1:19868`，DataNodeMapping 显式映射）；
  - 身份：虚构 realm `PRISENA.TEST`，主体 `alice`、`bob`、`nn/fixture.test`、`dn/fixture.test`，都只用 enctype 20；keytab 导出到权限 0600 的私有临时目录，用后删除；
  - 种子命名空间：中英文混排的目录并把 `dfs.ls.limit` 调小；超过 5,001 条的目录；目录被文件替换、symlink 路径、chmod 000 三种情形；alice 与 bob 各自的 Root；Parquet oracle、它的无扩展名副本与一个非 Parquet 文件；
  - 观测配置与脚本：audit 日志、`dfs.namenode.accesstime.precision=1`、NN RPC 方法日志、DN 的 DataXceiver 计数；按主体统计 `cmd=open`、atime 比对、RPC 方法普查、DN 连接计数；
  - T-N4 的负向配置开关；清理并确认不存在残留。
- **依赖**：无。
- **拥有路径**：`spikes/hdfs-app-acceptance/**`（新建，不进 Cargo workspace，尽量复用现有 HDFS spike 的 fixture 代码）；`LOCAL_ACCEPTANCE` 的 HDFS 节只交草稿，由 HD-6、HD-16 写进文档。
- **验收**：协调者在 Claude 命令沙箱之外运行一次 `browse` 配置，确认宿主机能连到 KDC 与 NN 端口、时钟偏差小于 5 min、种子数据完整、观察脚本有效（在容器内用一次 open 触发 atime 变化，以证明检测有效）、清理干净；记录耗时与磁盘占用。证据：协议库证明（fixture 自身）。`read` 配置在 HD-11 之前跑一次。
- **可并行**：全部；Docker 运行由协调者排期。
- **注意**：容器名 `prisena-hdfs-acceptance`，名字与端口都与 FTP/SFTP harness 不同；资源 3 GiB 内存、2 CPU、512 个 PID、384 MiB 状态 tmpfs；禁止真实凭证，端口只绑定 `127.0.0.1`，证据中不保存 keytab。

### HD-9 有界主机名解析（波次 4 E 线；WP-H2 可选；S）

- **目标**：按 D-H6 让 KDC、NN、DN 端点可以填主机名。
- **交付**：固定 2 个线程的 `getaddrinfo` 池，每次查询的 deadline 为 min(5 s, 操作剩余时间)，池满时拒绝；卡住的查询保留槽位与付费；每个名字最多冻结 8 个地址，在该操作或 Generation 内不变，只在连接失败时尝试下一个；去掉 `DnsNotImplemented` 的路径。合入之前，HD-3、HD-6 的界面提示“暂时只支持数字地址”。
- **依赖**：HD-1。
- **拥有路径**：`connection_registry/hdfs_access/` 的新文件 `resolve.rs`；`docs/HDFS_CONNECTIONS.md`。
- **验收**：注入解析器的单元测试（池满、deadline、冻结；设计正确性）；fixture 上用 `localhost` 主机名做一次 Check（协议库证明）；fmt、test、clippy。
- **可并行**：HD-3、HD-11。
- **注意**：`hdfs_access` 与 HD-5、HD-10 串行。

### HD-10 getLocatedFileInfo 与 Host 准备观察（波次 4 E 线；WP-H3，Stage F；M）

- **目标**：为 Activation Observation 与读取准备提供 Host 侧的 NN 观察（D-H12），产出保留的 content witness，以及按映射冻结的 DN 数字元组。
- **交付**：`NnClient::get_located_file_info(path, need_block_token)`，有界组装（逻辑上限 8 MiB，解码上限 16 MiB）后交给 `prisena_hdfs_file_observation::observe`；Host 侧观察每次重新获取、只访问 NN、用 `needBlockToken=false`，witness 保留在 Host 内有界、已付费的内存里，不使用 `prisena-hdfs-mapped-storage`（ADR-0245 第 17 条：Host 不得依赖它），DN 位置经 DataNodeMapping 得到数字元组（主机名需要 HD-9，或者用 IP 字面量）；witness 比较 API，供 HD-15 使用。
- **依赖**：HD-4、HD-5。
- **Host 依赖图门禁（ADR-0245 第 17 条）**：最多新增 `prisena-core → prisena-hdfs-file-observation` 一条边，前提是该 crate engine-free、只处理元数据（不读文件内容、不 mmap），并在同一 PR 中更新 `scripts/check-host-graph.sh`、写明授权理由；做不到时改用不新增任何边的实现。
- **拥有路径**：`crates/prisena-hdfs-nn/src/{transport.rs,proto.rs,lib.rs}`；`crates/prisena-core/Cargo.toml`（只在上述条件满足时新增 `prisena-hdfs-file-observation`）与 `Cargo.lock`；`scripts/check-host-graph.sh`（同一条边的授权与理由）；新文件 `crates/prisena-core/src/connection_registry/hdfs_access/observation.rs`；`docs/HDFS_REMOTE_READING.md`；新增边时同步 `docs/BUILD.md` 与 `docs/ARCHITECTURE.md` 中 Host 依赖边界的说明。
- **验收**：B-HD30（用 HD-4 的测试构造器合成响应；设计正确性）；`#[ignore]` fixture 测试对 oracle 文件验证 witness 完整，并确认 `needBlockToken=false` 不缺字段（协议库证明）；`bun run format-host:check`；fmt、test、clippy。
- **可并行**：HD-6、HD-11。
- **注意**：同一时间只允许一个改 `Cargo.lock` 的 PR；`hdfs_access` 串行；`scripts/check-host-graph.sh` 与 WP13-D（若触发）串行。

### HD-11 DN 传输 crate（波次 4 E 线；WP-H3，Stage F；L）

- **目标**：把 spike 中的 DN 读取提升为生产级的有界 crate，并让 NN 与 DN 共用同一个已测试过的 RFC 4752 状态机。
- **交付**：新 crate `prisena-hdfs-dn`：连到 GSS 监听的 SASL GSS 握手、带 block token 的 `OpReadBlock`、`BlockOpResponse`、`ClientReadStatus` 确认与 EOF；包的上限（包头 256 B，checksum 加数据 256 KiB，每段最多排队 2 个包，checksum stride 512–65536）；手写查表的 CRC32 与 CRC32C，不新增依赖；每段计数与付费沿用 NN 的 `Funding`/`Control` 模式，crate 内部不重试；进程内的 DN 测试对端，用于正向用例与 T-N5 的 DN 子集。`prisena-hdfs-nn` 把 `mechanism` 公开为窄 API 模块（例如 `prisena_hdfs_nn::sasl`），不另拆 crate。
- **依赖**：HD-0。可以与 HD-2 同时开工，但在 HD-2 之后合入，以便沿用其测试；与 HD-4 按 HD-2 → HD-4 → HD-11 的顺序 rebase。研究文档曾举例新 crate `prisena-hdfs-sasl`，计划按卡片的理由（改动更小）统一为不拆新 crate。
- **拥有路径**：`crates/prisena-hdfs-dn/**`（新建）；根 `Cargo.toml` 的 members 与 `Cargo.lock`；`crates/prisena-hdfs-nn/src/lib.rs`；`docs/HDFS_READER.md`、`docs/HDFS_REMOTE_READING.md` 中的 DN 传输状态；新 crate 合入后，由协调者更新 `AGENTS.md` 仓库范围一节的 crate 列表。
- **验收**：B-HD31：`#[ignore]` fixture 测试用 `read` 配置读取跨块边界的 range，与 oracle 比较（协议库证明，由协调者运行）；B-HD32 的 DN 部分（设计正确性）；fmt、test、clippy；`bun run format-host:check`，确认 engine-free Host 的依赖图不变。
- **可并行**：整个 WP-H2 线。
- **注意**：`Cargo.lock`；`prisena-hdfs-nn` 与 HD-2、HD-4、HD-10 依次 rebase。

### HD-12 Reader producer（波次 4 E 线；WP-H3，Stage F/C2；L）

- **目标**：让 `--hdfs-reader` 角色在隔离后的 Hello 之后真正工作；现在 startup 只交换 Stop/Stopped。
- **交付**：
  - 消费私有凭证通道：`SupplySlot::import` 配上真实的 ReaderFunding partition，按 D-H2 由 Host 的私有控制额度构造；
  - Reader 侧的 NN 客户端与 DN 客户端；
  - 初始观察：`getLocatedFileInfo(needBlockToken=true)`，与 Host 的 witness 比较；不一致时不读任何 DN；
  - 服务 `reader_range` 请求：把 range 拆成块段；读 DN，最多 2 个活动 attempt，每段最多 3 次尝试，在 15 s 窗口内；读到的数据先放进 quarantine；逐 range 做 NN fence，通过后交付；
  - 结束：关闭 payload 准入并 join；用预留的控制额度做最终 NN fence；关闭并 join 控制工作；退役各 owner；发出 ReaderDone 报告。任何结局都 drain。
- **依赖**：HD-10、HD-11。
- **拥有路径**：`crates/prisena-format-worker-runtime/src/` 的新文件 `hdfs_reader_serve.rs`，以及 `hdfs_reader_startup.rs` 中的接续部分；`crates/prisena-hdfs-auth/src/reader_supply.rs`；只在 codec 有缺口时改 `crates/prisena-format-plugin-contract/src/{hdfs_reader*.rs,reader_range.rs}`（会改变 BUILD_ID）；`docs/HDFS_READER.md`。
- **验收**：mock NN/DN（HD-11 的测试对端）上的单元测试：fence 失败时不交付；在初始观察、range、最终 fence 各阶段取消；B-HD34、B-HD35 的设计部分；B-HD42（设计正确性）；fmt、test、clippy；`bun run default-worker:check`。
- **可并行**：HD-6、HD-7。
- **注意**：`prisena-format-worker-runtime` 与 proto 都和 WP12d 冲突，先合入者固定描述符哈希（第 5.2 节）；Worker 依赖图较重，target 接近 100 GB。

### HD-13 Host Reader 编排与 Worker 准入（波次 4 E 线；WP-H3，Stage F/C2；L，必要时拆 a/b）

- **目标**：把 Host、Reader、Format Worker 三方串成一次完整的读取 Job，取代 Worker 对 Reader 供给的一律拒绝。
- **交付**：
  - Host 侧：用 HD-10 的观察生成数字 NN/DN 元组；只为该文件位置中出现的 DN 与 NN 做 TGS，得到精确的服务集；编码胶囊；启动 Reader（全应用最多 4 个），校验隔离后的 Hello 之后才供给；通过 `reader_grant` 把一次性的 SCM_RIGHTS range socket 交给 Format Worker；监督 deadline 与 watchdog，观察 exit 与 reap；向 Worker 发出最终回执；
  - Worker 侧：由 Host 已认证的控制消息构造 `ImportedHostFormatPartition`（D-H2）；原始来源、readiness、witness 与 partition 都存在时才准入供给；发布 Session 或结果之前，先消费最终回执；
  - 付费：聚合额度在 Reader 被 reap、Worker 的 alias 释放之后才归还；
  - 单个 PR 过大时，拆成 HD-13a（Host）与 HD-13b（Worker），HD-13b 依赖 HD-13a。
- **依赖**：HD-12。
- **拥有路径**：`crates/prisena-core/src/hdfs_reader_export.rs`；新文件 `crates/prisena-core/src/connection_registry/hdfs_access/reading.rs`；`crates/prisena-core/src/hdfs_account/reading*.rs`；`crates/prisena-format-plugin-host/src/hdfs_reader_startup.rs`（实现 `ReaderStartupAuthority`）；`crates/prisena-format-worker-runtime/src/{job.rs,source_range.rs,grpc/job_channel.rs}`；`crates/prisena-plugin-sdk/src/range_*`；必要时改 proto；文档：HDFS_READER、HDFS_ACCOUNTING、PLUGINS 的 Reader 一节。
- **验收**：原生（平台）B-HD33：Reader 隔离探针放在只在测试中启用的 feature 下（不进默认构建，用 `default-worker:check` 确认），NN/DN 元组可连，KDC 端口、DNS、canary 文件、普通 DN 端口都被拒，由协调者在 Claude 命令沙箱之外运行（Reader 本身仍在它的 Seatbelt profile 下运行）；设计正确性与原生：B-HD34、B-HD35、B-HD41；设计正确性：B-HD36（供给与 grant 的类型中没有凭证字段）、B-HD42；全量检查、`bun run format-host:check`、`bun run default-worker:check`。
- **可并行**：HD-7。
- **注意**：与 WP12d（runtime 与 proto）、`prisena-format-plugin-host` 冲突，串行。

### HD-14 Parquet Reader 后端与 `readerRange` 声明（波次 4 E 线；WP-H3，Stage F；M）

- **目标**：Parquet 插件通过 Reader 的 range 通道读取 HDFS 文件，并按 D-H13 用声明来表达协议适用性。
- **交付**：
  - `ReaderBacking` 的 range 通道变体，实现 `ParquetRandomAccess`；
  - **自带声明 schema v12**：引入枚举值 `readerRange`（生成器与校验随之更新），Parquet 的 `sources` 声明它；没有其他插件声明它；
  - Host 只对声明了 `readerRange`、并且原生适配器注册了该后端的插件准入 HDFS Open；
  - 用于 HDFS 来源的 Open Job：捕获预算不变，出处标为 observed-witness（HDFS）。
- **依赖**：HD-13（可以先在假 range 通道上开发）；排在 WP12d 的声明 schema v11 之后，v12 建立在 v11 之上。
- **拥有路径**：`plugins/formats/parquet/native/src/{source.rs,lib.rs}`；`plugins/formats/parquet/plugin.json` 与生成文件；`scripts/format-plugins.ts` 与声明 schema（升到 v12）；`docs/PLUGINS.md` 的 `sources` 表。
- **验收**：插件测试覆盖 B-HD43 的设计部分；`bun run format-plugins:check`、`bun run plugin-imports:check`、`bun run frontend-selection:check`、`bun run default-worker:check`，以及全量检查。
- **注意**：与 WP12d、WP12e（声明 schema、Parquet `source.rs` 与 `lib.rs`、`docs/PLUGINS.md` 的 `sources` 表）串行，生成文件在 rebase 后重新生成；WP14 不改声明，与本卡没有声明冲突。

### HD-15 WP-H3：Open As 与 Activation 衔接（波次 4 E 线；WP-H3；M）

- **目标**：把浏览器的两种选择意图接到 HDFS 的 Activation Observation 与 Open As（ADR-0227 第 5、6 条）。浏览器本身不发起任何位置或 token 请求。
- **交付**：
  - 通用的显式 Open As：针对不透明的普通文件 Entry，包括无扩展名文件；native 校验 Root、generation、Entry、producer、形状与 `readerRange` 适用性，Worker 校验真实格式；
  - 两种意图：`CurrentNameBinding` 做一次新的 Activation Observation，打开该路径当前的对象；`SameObservedObject` 要求 fileId 等于列举时观察到的身份，已有保留的 Session 时还要比较完整 witness、Revision 与 Binding；
  - Session 复用：聚焦已经打开的 Tab，不访问网络；不一致时不把旧证据标为当前；“打开最新”建立新的观察与 Session；
  - 识别只用 `.parquet`/`.pq` 扩展名提示，不做 marker probe（D-H16）。
- **依赖**：HD-6、HD-14。
- **拥有路径**：`workspace_browser/application/{open.rs,recognition.rs}` 的 HDFS 部分；`crates/prisena-format-plugin-host/src/recognition.rs` 与 `crates/prisena-core/src/source_authority.rs` 的 HDFS 部分（第 5 节分给 WP-H3）；`src-tauri` 中 Open 命令的 HDFS 分支；wire 类型；前端 Explorer 的 Open 与 Open As；`src/i18n/en.ts`；文档：HDFS_CONNECTIONS（Recognition/activation 一节）、PRODUCT_MAP、README、CHANGELOG。
- **验收**：原生（owner，HD-8 的 `read` 配置）B-HD37、B-HD38、B-HD40；设计正确性：意图映射与 witness 比较的单元测试；全量检查、native smoke，以及 light/dark、最小窗口、键盘。
- **注意**：与 WP12（`open.rs`、Explorer 中的 Open Copy）串行；`application/recognition.rs` 归 WP14-2，本卡在它之后只改其中的 HDFS 部分（第 5.2 节）。

### HD-16 Stage F 验收包与读取侧防御性测试（波次 4 E 线；WP-H3；M）

- **brief 第一段**：同 HD-2 的固定写法，并加一句：“变异操作只针对本地自有 fixture 中的测试文件。”
- **目标**：补齐 Stage F 的 exit evidence 与 T-N5。
- **交付**：变异矩阵：在各屏障处执行 append、truncate+regrow、覆盖或重建（ABA）、concat，期望判为来源漂移，不发布部分结果；T-N5 的剩余部分：ERROR_ACCESS_TOKEN 之后不换 token 重试，以及 Reader 隔离探针的回归；B-HD44 的测量。
- **依赖**：HD-15、HD-13。
- **拥有路径**：`spikes/hdfs-app-acceptance/` 中 `read` 配置的变异脚本；`prisena-format-worker-runtime` 中只在测试中启用的屏障 feature（例如 `hdfs-reader-test-barriers`：在初始观察之后、range 之间、最终 fence 之前暂停；不进默认构建，用 `default-worker:check` 确认）；`docs/LOCAL_ACCEPTANCE.md` 的 Stage F 节；`docs/HDFS_IMPLEMENTATION_PLAN.md` 的完成状态。
- **验收**：B-HD39：协调者在 fixture 上执行（协议库证明），owner 执行其中的子集（原生）；B-HD32、B-HD33 的剩余部分；B-HD44（性能）；fmt、test、clippy。

## 5. 文件所有权与冲突规则

### 5.1 按波次的所有权

“冻结”表示该波次中任何工作包都不得修改；需要改动时由协调者另行安排。

| 路径 | 波次 0 | 波次 1 | 波次 2 / 2b | 波次 3 | 波次 4 |
| --- | --- | --- | --- | --- | --- |
| `crates/prisena-core/src/workspace_root.rs` | WP3 | 冻结 | WP7 | 只经 Browser 接口，不直接改 | WP12f0（只改 `RemoteRootFacts`）、WP14-2（只改 `RemoteRecognition`）、WP-L；WP-F 不改；见 5.2 |
| `src-tauri/src/host.rs` | WP3 | 冻结 | WP7 | 同上 | WP12f、WP-F、WP-L；HD-6、HD-15（HDFS 部分）；见 5.2 |
| `crates/prisena-core/src/host.rs`（浏览器部分） | WP3 | 冻结 | WP7 | — | WP12f（Session 记录与配额释放钩子）、WP-L |
| `crates/prisena-core/src/remote_discovery.rs` | — | WP5 | WP7（只改调用点）、WP9 | — | WP-L（只删旧路径的调用方，如有） |
| `src-tauri/src/remote_roots.rs` | — | 冻结 | WP9（按 D2） | — | HD-6（HDFS 部分）；WP-L（旧路径部分），见 5.2 |
| `crates/prisena-core/src/connection_registry.rs` | WP3（最小改动） | 冻结 | WP7（订阅 Rebinding 事件） | WP10b、WP11b、HDFS 轨道，三者串行 | HD-3（HDFS Check 路由）、HD-6（HDFS 挂载获取）；WP12 只调用现有获取 API |
| `crates/prisena-core/src/application_settings.rs` | — | — | — | Connections owner 串行：HDFS（已用 V6）→ SFTP → FTP | 不改：WP12–WP14 与 HD 卡都不新增设置（HDFS 以后要改，就用 local V9 / portable V8） |
| `crates/prisena-hdfs-nn/` 等 HDFS crate | WP-H0b（只限 `listing.rs` 比较器） | HDFS 轨道 | HDFS 轨道 | HDFS 轨道 | HDFS 轨道：`prisena-hdfs-nn` 按 HD-2 → HD-4 → HD-11/HD-10 的顺序；新 crate `prisena-hdfs-dn` 归 HD-11 |
| `crates/prisena-format-plugin-host/src/candidate_fs.rs` | — | WP4 | WP7（接线） | — | — |
| `recognition.rs`、`source_authority.rs` | — | 冻结 | WP7 | WP-H3（HDFS 部分） | `recognition.rs`：WP14-2（只加布局规则访问器）；`source_authority.rs`：WP12d（`captured_copy`）；HDFS 部分仍归 WP-H3（HD-15） |
| `workspace_browser/contract.rs` 与 wire 根类型 | WP0 | 只能经 CR | 只能经 CR | 只能经 CR | 只能经 CR；CR 通道一次只开一个（WP14-1 先行；HD-6 如需 HDFS 披露原因也排队） |
| `workspace_browser/` 核心文件 | — | WP2 | WP7（接线）、WP8/WP9（policy 各自一节） | — | WP14-2（`browser.rs`、`reconcile.rs`、`projection.rs`、新 `browser/layout.rs`）；WP12a（`scheduler.rs`、`policy.rs` 只追加）；WP-P（D8 标注）；WP13-0（`core_tests.rs`）；HD-6（`scheduler.rs`、`browser.rs` 的 HDFS 预算分支）、HD-7（`policy.rs` 的 HDFS 一节）；触发后 WP13-A/B/Cb；见 5.2 |
| `workspace_browser/sim/` | — | WP1 | WP1（维护） | — | 触发后 WP13-A/B/Cb（扩展性质测试） |
| `workspace_browser/driver/<source>/` | — | WP4、WP5、WP-H1 | WP8、WP9、WP10a、WP11a | WP10b、WP11b、WP-H2 | WP12b（`sftp/`）、WP12c（`ftp/`）、WP14-4（只加 harness 断言）、触发后 WP13-A（`s3/`）；`hdfs/` 归 HDFS 轨道（HD-4、HD-5、HD-7） |
| 新前端文件（reducer、hook） | — | WP6 | WP7（接线） | WP10b、WP11b（状态文案） | WP12g、WP14-3；HD-6（`useStorageBrowser.ts` 的 HDFS 部分）；触发后 WP13-B/Cc |
| `src/api/nativeInspectorApi.ts`、`src/workbench/useWorkspaceSources.ts` | — | 冻结 | WP7 | — | WP-L |
| `src/components/explorer/` | — | WP6 | WP7 | — | WP12g、WP14-3、WP13-U；HD-6、HD-15（HDFS 部分）；见 5.2 |
| `src/components/connections/` | — | — | — | Connections owner 串行 | HD-3、HD-6（HDFS 部分） |
| `Cargo.toml` / `Cargo.lock` | — | WP4（仅当 D5 选了 crate） | WP10a、WP11a（一次一个） | HDFS 轨道（依赖采用） | WP12–WP14 不新增依赖；触发后的 WP13-D（需新 ADR）；HDFS 轨道的 HD-10（工作区内依赖）与 HD-11（新的工作区 crate），一次一个 |
| `docs/ARCHITECTURE.md` | WP0（建分节） | 各 WP 只改自己的子节 | WP7（整合） | 各 WP 只改自己的子节 | 各 WP 只改自己的子节；WP12h 整合 WP12 子节；HDFS 子节归 HDFS 线；WP-L 删除旧路径的描述 |
| `docs/HDFS_*.md` | WP-H0 | HDFS 轨道 | HDFS 轨道 | HDFS 轨道 | HDFS 轨道（HD-0 起，各卡只改自己的段落） |
| `crates/prisena-format-plugin-contract/proto/format_worker.proto`、`crates/prisena-format-worker-runtime/src/` | — | — | — | — | WP12d；HD-12、HD-13、HD-16（与 WP12d 串行，见 5.2） |
| `crates/prisena-core/src/captured_copy/`（新） | — | — | — | — | WP12a |
| `scripts/format-plugins.ts`、声明 schema、`plugins/formats/*/plugin.json` 与生成文件 | — | — | — | — | WP12d（schema v11）、WP12e（Parquet 声明）→ HD-14（schema v12 与 Parquet 的 `readerRange`）；Parquet native `source.rs`、`lib.rs` 也按 WP12e → HD-14 串行 |
| `crates/prisena-core/src/host_api.rs` 与生成的 wire | — | — | — | — | WP12f0；HD-3、HD-6、HD-15（HDFS 部分）；其他 wire 改动 rebase 后重跑 `bun run wire:write` |
| `src-tauri/src/format_plugin_runtime.rs` | — | — | — | — | WP14-2（`remote_recognition()`） |
| `crates/prisena-core/src/workspace_browser/application.rs` 与 `application/` | — | — | WP7 | WP10b、WP11b（`sftp_source`、`ftps_source`） | WP-F（`application.rs` 的开关）；WP12f（`open.rs`、新 `captured_open.rs`）；WP14-2（`recognition.rs`）；HD-6（新 `hdfs_source.rs`、`source.rs` 的 HDFS 拒绝、`application.rs` 最小改动）、HD-7（`hdfs_source.rs`）、HD-15（`open.rs`、`recognition.rs` 的 HDFS 部分）；见 5.2 |
| `crates/prisena-schemas/src/registry.rs`（手写） | — | — | — | — | WP12f0、HD-3、HD-6、HD-15；见 5.2 |
| `docs/PLUGINS.md` | — | — | — | — | WP12d（`sources` 表、Bounds and authority）→ HD-14（`sources` 表）；WP14-2（Recognition 一段）；HD-13（Reader 一节） |
| `src/api/browserFixtures.ts`、`src/workbench/storageBrowserMock.ts` | — | — | — | — | WP12g、WP14-3、HD-3，各加自己的 fixture |
| `scripts/check-host-graph.sh` | — | — | — | — | HD-10（ADR-0245 第 17 条）；触发后的 WP13-D；串行 |
| `docs/LOCAL_ACCEPTANCE.md` | — | — | — | — | WP-A0（run-sheet）；WP12h、WP14-4、HD-6（HDFS 节）、HD-16（Stage F 节）各加自己的一节；WP13-M 的一步并入 run-sheet |
| `spikes/storage-browser-sftp/`、`spikes/storage-browser-ftp/` | — | — | WP10a、WP11a | — | WP12b、WP12c（捕获场景）、WP14-4（fixture）、WP-P/WP13-M（测量）；容器时段排他 |
| `spikes/hdfs-app-acceptance/`（新） | — | — | — | — | HD-8（fixture）、HD-16（变异脚本）；Docker 时段由协调者排期 |

### 5.2 共享文件规则

- **生成文件**：`schemas/*.schema.json`、`src/generated/wire/*`，以及插件生成文件。冲突时不手工合并：rebase 之后重新运行 `bun run wire:write`（或 `bun run format-plugins:write`），再提交。
- **契约变更请求（CR）**：WP0 合入之后，`contract.rs` 与 wire 根类型的任何修改，都由契约 owner 串行处理。契约 owner 默认是 WP0 的 Agent；WP0 完成后由协调者指定。
  - 发起方在 map issue 中写明需求；
  - 契约 owner 提交一个只改契约的小 PR；
  - 合入后，各工作包 rebase。
- **依赖**：同一时间只允许一个修改 `Cargo.lock` 的 PR，其他 PR 等它合入后再 rebase。采用依赖时，manifest、lock、inventory 与许可证记录要一起提交。
- **settings 版本号**：HDFS 已经使用 local V6/portable V5（#871 已合入）。SFTP、FTP 的变体依次使用之后的版本号，由 Connections owner 统一分配；迁移测试覆盖从 V5 到最新版本。
- **i18n**：每个工作包只在自己的 key 前缀下追加（`storageBrowser.`、`connections.sftp.`、`connections.ftp.`），不改其他工作包的 key。
- **CHANGELOG.md**：每个 PR 在 Unreleased 下追加自己的条目，冲突时按拼接解决。
- **共享计数类常量与 fixture**：stacked PR 各自能通过，合在一起可能失败。合并前在集成分支上一起验证。

**波次 4 的共享文件规则**：
- **`format_worker.proto` 与 Worker runtime**：WP12d 与 HDFS 轨道的 HD-12、HD-13（Reader supply、Job channel）以及 HD-16 的测试屏障 feature 对 `crates/prisena-format-plugin-contract/proto/format_worker.proto` 和 `crates/prisena-format-worker-runtime/src/` 的改动串行进行。开工前与 HDFS worktree 的负责人确认；先合入的一方固定描述符哈希，另一方 rebase 后重新固定，并重跑 `bun run default-worker:check`、`bun run format-host:check` 与 Rust 三项检查。
- **契约 CR 通道一次只开一个**：当前是 WP14-1（`BrowserViewStatus.layoutHint`）；WP13-B2、WP13-Ca 只在触发后排队。不经 `contract.rs`/`wire.rs` 的 WebView wire 改动（例如 WP12f0 的 `host_api.rs` 与 `RemoteRootFacts`）不占 CR 通道，但生成文件冲突同样按“rebase 后重跑 `bun run wire:write`”处理。
- **WP-L 的先后**：WP-L 排在同期进行中的 WP12f、WP14-2、HD-3、HD-6 之后；其中尚未开工的卡片，在 WP-L 合入后从新的 main 开分支。WP-L 与它们不同时修改 `src-tauri/src/remote_roots.rs`、`src-tauri/src/host.rs`、`crates/prisena-core/src/connection_registry.rs`、`workspace_root.rs`。
- **`open.rs`、`application/source.rs` 与 Explorer**：WP12f、WP12g（Open Copy）、HD-6、HD-15（HDFS 浏览与 Open As）、WP-F（默认开关）串行，或者在集成分支上一起验证；HDFS 只改自己的分支。
- **`src-tauri/src/host.rs`（WP12f 与 WP-F）**：两者不同时修改这个文件。先满足门槛的一方先合入，另一方 rebase 后重跑全部检查和 native smoke。WP12f 把编排放在新文件 `application/captured_open.rs`，`host.rs` 只加最小的分支调用；WP-F 只改开关的默认值与回退选择，不重排 accept/dispatch 的结构。WP-L 的先后见上一条。
- **`workspace_root.rs`**：WP12f0 只改 `RemoteRootFacts`，WP14-2 只改 `RemoteRecognition`；WP-F 不改这个文件（开关在 `workspace_browser/application.rs` 与 `src-tauri/src/host.rs`）；WP-L 按上面的先后删除旧路径。
- **Browser 核心文件**：`browser.rs`、`reconcile.rs`、`projection.rs` 上，WP14-2（状态字段与移除钩子）先合入；触发后的 WP13-A、WP13-B、WP13-Cb 串行，或者在集成分支上一起验证。`scheduler.rs`、`policy.rs` 上，WP-P 的 D8 标注与数值修正优先，改数值时通知 HDFS 线；WP12a 只追加 `captured_copy` 一节；HD-6 只改 HDFS 的预算分支，HD-7 只改 HDFS 一节；WP13-A、WP13-Cb 各改自己的一节。
- **插件声明 schema 与生成文件**：WP12d 把声明 schema 升到 v11（只加 `capturedCopy`），WP12e 改 Parquet 声明；之后 HD-14 自带 v12（只加 `readerRange`，ADR-0245 D-H13），建立在 v11 之上。WP14 不改声明，只在 `recognition.rs` 读取已编译的规则。冲突时 rebase 后重跑 `bun run format-plugins:write`。
- **`application/recognition.rs`**：归 WP14-2（把布局规则交给 S3、SFTP、FTPS 引擎）；HD-15 在 WP14-2 之后只改其中的 HDFS 部分。WP12 的 Open Copy 由 `RemoteRootFacts.fileOpen` 与插件声明驱动，不改文件候选的 callability；确需修改时在 #912 协调。
- **Explorer 与 i18n**：`storageBrowserRows.ts`、`StorageBrowserTree.tsx`、`en.ts` 由 WP12g、WP14-3、WP13-U、WP-F 共享。各卡只在自己的前缀或键下追加，rebase 时按前缀拼接：WP12g 用 `storageBrowser.copy.`、`connections.sftp.`、`connections.ftp.`（FTPS 沿用现有的 `connections.ftp.` 命名空间），并替换现有的 `storageBrowser.summary.sftpNoOpen`、`storageBrowser.summary.ftpsNoOpen` 两个键；WP13-U 只新增 `storageBrowser.summary.sourceOrder`；WP14-3 用 `storageBrowser.layout.`；HD-3、HD-6 用现有的 `connections.hdfs*` 键（例如要改的 `connections.hdfsSavedMessage`）与新前缀 `storageBrowser.hdfs.`；触发后另有 `storageBrowser.search.`、`storageBrowser.index.`。文件行的 Open 只归 WP12g。
- **容器 harness**：`spikes/storage-browser-{sftp,ftp}/run.sh` 的容器名与端口固定。WP12b、WP12c、WP14-4、WP-P/WP13-M 的运行时段由协调者排他安排；结果写入各自的子目录。HDFS 验收 fixture（HD-8，容器 `prisena-hdfs-acceptance`，只绑定 `127.0.0.1` 的 18088、18020、19868）名字与端口都不同，Docker 时段同样由协调者排期。
- **`Cargo.lock`**：HD-10（`prisena-core` 的工作区内依赖，受 ADR-0245 第 17 条约束）与 HD-11（新的工作区 crate）也遵守“同一时间只有一个改 lock 的 PR”。
- **`crates/prisena-schemas/src/registry.rs`**：手写的注册文件，WP12f0、HD-3、HD-6、HD-15 都会改。冲突时人工合并各自的注册项，不删对方的条目，再重跑 `bun run wire:write` 与 `bun run wire:check`；只重跑生成命令解决不了它的冲突。
- **Parquet native 与 `docs/PLUGINS.md` 的 `sources` 表**：`plugins/formats/parquet/native/src/{lib.rs,source.rs}` 与 `sources` 表上，WP12d、WP12e 在先，HD-14 在后，各自只加自己的分支与行。
- **fixture 与 mock 文件**：`src/api/browserFixtures.ts`（WP12g、HD-3）、`src/workbench/storageBrowserMock.ts`（WP12g、WP14-3）上，各卡只追加自己的 fixture，冲突时拼接。
- **`scripts/check-host-graph.sh`**：HD-10 与触发后的 WP13-D 串行；每条新边都要写明授权理由，并通过 `bun run format-host:check`。
- **`docs/LOCAL_ACCEPTANCE.md`**：WP-A0 拥有 run-sheet；WP12h、WP14-4 各加自己的一节；其他卡片的 owner 步骤并入 run-sheet 时只追加。

## 6. Agent 执行规程

### 6.1 开工

1. 在 map issue 中认领工作包，确认依赖已合入、相关决策门已通过。触发型卡片（WP13-A 至 WP13-D）还须有协调者在 #912 记录的 go；WP-F、WP-L 还须满足卡片中的门槛。
2. 从最新的 main 新建 worktree 和分支：`git worktree add <dir> -b sb/<wp-id>-<slug> origin/main`。不要往其他 worktree 或主检出里写文件；跨 worktree 写入被拒绝时，也不要请协调者代写。
3. Cargo 目标目录：每个 worktree 用自己的 `CARGO_TARGET_DIR`。如果为了省磁盘必须共用，做最终检查之前：
   - 先用 `pgrep -x cargo` 确认没有其他构建在跑；
   - 再 `touch` 本 worktree 的 `.rs` 源文件；
   - 确认 `Compiling prisena-…` 指向的是本 worktree。

   原因是：共用的 target 可能把另一个 checkout 的构建当成“新鲜”结果。
4. 阅读 AGENTS.md、本文第 5–6 节和本 WP 卡片、完整设计中卡片列出的章节；涉及 HDFS 时，再读 HDFS 指南的对应章节。

### 6.2 开发中

- 只改本 WP 拥有的路径。需要改其他路径时，在 map issue 中提出，由该路径的 owner 处理。
- **禁止**：
  - 新增依赖——除非本 WP 正是该依赖决策门的持有者；
  - 修改 HDFS 的凭证、保护、RPC 白名单或额度（只约束 HDFS 线以外的工作包；HD 卡按 ADR-0245 的决定修改）；
  - 把秘密、keytab、token、provider handle 或原生 cursor 放进 WebView 类型；
  - 放宽 Tauri capability 或 CSP；
  - 用 Browser Mock 声称 native 已经验证；
  - 把建议写成已实现的事实。
- 跨 WebView 的类型只在 Rust 中定义，TypeScript 由生成链产出，不手写镜像。
- 容器 harness（`spikes/storage-browser-{sftp,ftp}/run.sh`）只在协调者安排的时段运行；测量与 harness 的结果写入本 WP 自己的子目录。
- 发现与设计冲突的事实时，停下来，在 map issue 中记录，不要自行修改设计。

### 6.3 检查

- 按 AGENTS 的验证矩阵：

| 改动类型 | 必跑检查 |
| --- | --- |
| Rust | `cargo fmt --all -- --check`、`cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings` |
| 前端 | `bun run build`、`bun test tests` |
| wire | `bun run wire:check` |
| 桥接或后端行为 | 按 [LOCAL_ACCEPTANCE](../LOCAL_ACCEPTANCE.md) 做 native smoke |
| UI | system/light/dark/最小窗口和键盘检查 |

- PR 描述里写明：执行了哪些检查；对应哪些验收 ID；哪些没有执行、原因是什么；每项证据属于四类中的哪一类。

### 6.4 PR 与合并

- 一个工作包一个 PR。需要时可以拆成依赖链上的几个小 PR，例如 WP1 的 harness API 先行。
- **评审**：至少做一轮独立评审 Agent（例如 `/code-review`），修复后复评，直到没有未解决的 P0/P1。
- **合并**：
  - owner 一次性授权之后，由协调者按依赖顺序 squash-merge；
  - 合并前把 PR rebase 到最新的 main，并在本地对将要合入的树跑完检查（仓库没有 CI）；
  - stacked PR 先在集成分支上一起验证；
  - 第 5.2 节规定了先后的文件（例如 `src-tauri/src/host.rs` 上的 WP12f 与 WP-F），后合入的一方 rebase 后重跑全部检查，涉及桥接或后端行为时重做 native smoke。
- **合并后**：在 map issue 中更新状态，通知下游工作包 rebase。

### 6.5 brief 模板（协调者发给 Agent）

```text
工作包：<WP-id 名称>
目标：<一句话>
基线：最新 origin/main，须已包含 <依赖的 WP/PR>
拥有路径：<列表>（只改这些）
冻结接口：<contract.rs 中的类型/trait；wire 根类型>
必读：AGENTS.md；docs/research/storage-browser-execution-plan-20261029.md 第 5–6 节与本卡；完整设计第 <章节> 节
决策门：<已通过的 D-id 及结论>
交付：<代码/测试/文档>；一个 PR，分支 sb/<wp-id>-<slug>
验收：<B-id 列表>；检查：<命令>
禁止：第 6.2 节中与本 WP 相关的各项
完成后：在 map issue 回报 PR 链接、已执行和未执行的检查、遗留问题
```

## 7. 集成检查点

| 检查点 | 时机 | 必须成立 | 证据类别 |
| --- | --- | --- | --- |
| CP0 | 波次 0 结束 | WP0 的契约与 proposed ADR 已合入；WP3 已合入（B23、B24 的 native smoke 通过）；WP-H0b 已合入（混排名字的单元测试通过）；WP-H0 文档 PR 已交 HDFS owner；D1–D5 已有结论 | 设计正确性；原生验收（WP3） |
| CP1 | 波次 1 结束 | WP1 的性质测试在 WP2 核心上通过；WP4、WP5 的 Driver 单元与平台测试通过；WP6 的 reducer 测试通过；WP-H1 的 mock 一致性测试通过；原型测量数据已交 D8 | 设计正确性；平台证明 |
| CP2 | 波次 2b 结束 | WP7 的 parity native smoke 通过；WP8 的 Local 自动同步、WP9 的 S3 窗口刷新通过 native 验收；BrowserPolicy 数值已确定（D8） | 原生验收；性能 |
| CP3 | 波次 3 结束 | WP10b、WP11b 的只读浏览试点通过 native 验收（WP-A0 中 SFTP、FTPS 的块）；文档已同步：ARCHITECTURE、PRODUCT_MAP、README 中的限制、SECURITY 威胁模型、CHANGELOG。WP-H2 的 native 验收已移到 HDFS 线的 CP-H2（ADR-0245） | 协议库证明；原生验收 |
| CP4 | 默认切换（WP-F 合入前） | WP-P 的证据已发布：Local/S3 的 parity 没有倒退，或者差距已补齐、已在 #912 明确接受；owner 完成 WP3、WP7、WP8、WP9 的 native 验收；D8 已采纳。SFTP/FTPS 在默认路径上保持不开放（现有的拒绝行为或单独的显式开关），直到 WP10b、WP11b 的 native 验收通过；WP-F 带一份短 ADR，并给 ADR-0240、ADR-0241 加状态前言 | 性能；原生验收 |
| CP5 | 旧路径删除（WP-L 合入前） | WP-F 已合并；owner 在默认路径上完成 native 验收；没有未解决的 parity 问题；SFTP/FTPS 的默认路径门与它们的 native 验收状态一致，不随回退开关删除；ARCHITECTURE、PRODUCT_MAP、README 已同步 | 原生验收 |

## 8. 来源接入清单

### 8.1 当前五类来源的能力声明

| 能力轴 | Local | S3 通用桶 | S3 目录桶 | HDFS | SFTP v3 | FTP/FTPS |
| --- | --- | --- | --- | --- | --- | --- |
| 枚举方式 | 进程内目录流 | 原生 token + StartAfter | token | 按名字续列（startAfter） | 连接内 handle | 不可续传的数据流 |
| 比较器 | 无原生序（APFS hash 序） | UTF-8 无符号字节 | 无序 | Java 有符号字节 | 未指定 | 未指定 |
| 跨操作续列 | 否；观察期间可持有流 | 是 | token 有效期内 | 是 | 否 | 否 |
| 页一致性 | 遍历观察 | 每个 key 强一致（AWS）；兼容端点 Unknown | Unknown | 单批命名空间一致，待资格化 | 遍历观察 | 遍历观察 |
| 完成信号 | 目录流结束 | IsTruncated=false | 同左 | remainingEntries=0 | SSH_FX_EOF，只算 ServerReported（OpenSSH 会静默跳过 lstat 失败项） | 数据 EOF + 226（FTPS 另需 close_notify）；ServerReported 或 KnownTruncated |
| 定点 probe | ExactName（getattrlistbulk） | HEAD / prefix list | 同左 | 无；改为区间重列，待资格化 | PathResolvable（LSTAT） | Ambiguous（MLST 550） |
| 跨操作对象身份 | dev+ino+birthtime | 无（ETag 只是 validator） | 无 | fileId | 无 | 无（unique 只在本控制连接内有效） |
| 变化提示 | FSEvents | 无（事件通知需要额外基础设施） | 无 | 无（inotify 需超级用户） | 无 | 无 |
| 读取 profile | 现有 FD witness | 现有条件读 | 未资格化 | ADR-0226，由 Reader 角色执行 | Host 捕获副本（ADR-0242，WP12）；实时读取延后 | Host 捕获副本（ADR-0242，WP12）；实时读取不资格化 |

### 8.2 新来源接入模板（SMB、WebDAV、其他对象存储等）

1. **语义**：locator、编码与比较规则、目录实体还是 prefix、链接与特殊项、rename 与替换。
2. **能力**：按 8.1 逐轴填写，并分别注明“协议宣称 / 客户端实现 / 服务端协商 / 应用验收”四者。
3. **认证与信任**：native 凭证入口、原 Binding 关联、每操作授权、端点与证书策略、拒绝降级。
4. **预算与生命周期**：分配前限界；请求、重试和字节统计；取消结算状态机；Quarantined。
5. **同步**：变化来源的语义，或者纯校准；完成证据与 CompletenessBasis。
6. **读取资格**：是否开放；source profile（实时读取，或者像 ADR-0242 那样的显式捕获副本）；需要哪些 ADR。
7. **工作包**：拆成两段——Driver 加 harness（a 段）、连接/凭证/UI（b 段），按第 5 节的规则排入波次。

## 9. 风险与回退

- **双轨开关**：WP7 保留旧的 RootSource 路径作为内部开关，直到 Local/S3 parity 通过 native 验收；WP8/WP9 之前自动同步默认关闭。回退就是关闭开关。浏览器没有持久化状态，不需要数据回滚。波次 4 中，WP-F 把新路径设为默认，旧路径保留为显式回退开关；WP-L 删除旧路径与开关（第 4 节）。
- **关键路径风险**：WP2 的规模最大。WP1 提前提供 harness API，可以降低集成风险。
- **HDFS 依赖风险**：按 ADR-0245，WP-H2 只依赖 Stage C1（Host 凭证与保护，[#814](https://github.com/prisena/prisena/issues/814) 是它的出口）与 Stage E 的其余部分；[#804](https://github.com/prisena/prisena/issues/804) 的负向一致性测试是 C1 与 Stage F 的前置；[#788](https://github.com/prisena/prisena/issues/788) 改为 WP-H3 的出口（D-H10，协调者在合并后更新 issue）。HDFS 线不在浏览器的关键路径上。HDFS 发现启用之前，浏览器对 HDFS 的承诺只存在于设计文档中。
- **决策延迟**：按第 2 节的“决策未定时的默认行为”处理，不阻塞其他波次。
- **已知陷阱**：
  - 共用 Cargo target 会让别的 worktree 的构建冒充本 worktree 的结果，按 6.1 处理；
  - stacked PR 各自通过、合在一起失败，合并前在集成分支上一起验证；
  - 子 Agent 写其他 worktree 会被拒绝，不要通过协调者代写来绕过；
  - Browser 面板的截图可能是过期画面，以 DOM 读取的结果为准；
  - zsh 会把 `$branch:r…` 解析成修饰符，要写成 `${branch}:refs/…`。
