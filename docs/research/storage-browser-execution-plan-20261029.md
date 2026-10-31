# 通用存储浏览器：并行执行计划

日期：2026-10-29。

**状态：owner 于 2026-10-29 接受本计划开始执行，并对决策门 D1–D8 一次性选择“全部按推荐”（见第 2 节末的结论）；D9–D11 仍后置。** 本文不是 ADR、已实现能力或 native 验收；不授权任何依赖采用、凭证来源、网络权限、远程部署或 HDFS 政策变更，这些仍由各自的 ADR、依赖采用 PR 和 HDFS 轨道决定。决策门未通过的工作包不得开工。

- **设计依据**：[完整设计](storage-browser-complete-design-20261029.md)（含第二轮修订）、[第二轮复审](storage-browser-opus-hdfs-alignment-review-20261029.md)、[评审记录](storage-browser-review-record-20261029.md)。
- **代码基线**：main `eca77401`。撰写期间 main 从 `a499f5eb` 前进到这里；浏览器核心代码没有变化，HDFS 的协议化设置、路径编辑和 native keytab 输入已经实现。
- **HDFS**：HDFS 的凭证、保护、source kernel、读取和 Connection 工作仍按 [HDFS 实现计划](../HDFS_IMPLEMENTATION_PLAN.md)推进，并按 [ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md) 在独立 worktree 中接入应用。本文只安排浏览器与 HDFS 的接点，不重排 HDFS 自己的 Stage A–I。WP-H 系列须与该 worktree 的负责人协调，不在两处同时修改同一文件。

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
| S3 通用桶 | 交付：WP5、WP7 | 交付：按窗口预算化刷新（WP9；lease 语义见 D2） | 沿用扩展名；远程 marker 后置（D11） | 沿用现有条件读 |
| S3 目录桶 / 兼容端点 | 目录桶 v1 为 NotQualified；兼容端点一致性默认 Unknown | 同 S3，按端点资格 | 同 S3 | 沿用；兼容端点的 If-Match 逐端点资格化 |
| HDFS | Connection 设置、路径编辑、keytab 输入已实现（#871、#877）；浏览由 HDFS 轨道完成：WP-H0b、WP-H1、WP-H2，随 HDFS Stage E | 门控：D3 | 扩展名提示 + 显式 Open As（HDFS Stage F） | HDFS Stage F–H，由 Reader 角色执行；本计划只做选择意图衔接（WP-H3） |
| SFTP over SSH | D6 通过后交付只读浏览试点：WP10a、WP10b | 预算化校准，随 WP10b | 扩展名 | 后置：D10、WP12 |
| FTP / FTPS | D7 通过后交付只读浏览试点：WP11a、WP11b | 预算化校准，采用 ServerReported 镜像语义 | 扩展名 | 后置：D10、WP12 |
| 其他（SMB、WebDAV、其他对象存储） | 按第 8 节模板另立工作包 | 同左 | 同左 | 同左 |

**不在本计划范围内**：
- 远程写入、复制或双向同步；
- Catalog 接入与远程表 Open（D11、WP14）；
- 有界磁盘索引（D9、WP13）；
- SFTP/FTP 的文件读取（D10、WP12）；
- HDFS 自身的凭证、保护、source kernel、Reader 角色和读取（HDFS 实现计划 Stage A–D、F–I）。

## 2. 决策门

| ID | 决策内容 | 推荐默认 | 决定者 | 阻塞 |
| --- | --- | --- | --- | --- |
| D1 | 采纳 StorageBrowser 观察契约并写 ADR。契约包括：跨 WebView 的观察命令与事件、观察与操作分离、resident/pinned 身份、Coverage/EndEvidence/CompletenessBasis、三段式授权 | 采纳；ADR 由 WP0 起草 | 项目 owner | WP0 合入 |
| D2 | S3 后台校准是否每轮重新获取 AccessLease。这是行为变化：vault 锁定后后台会暂停 | 每轮获取；若保持现状，Status 中须披露“使用挂载时的凭证代次” | 项目 owner | WP9 启用（WP5 实现两种获取方式的策略开关） |
| D3 | HDFS：激活观察是否授权预算化的周期性新发现操作，以及 KDC/NN 失败的分类 | 按完整设计第 5 节的推荐规则 | HDFS owner | WP-H2 的自动同步部分 |
| D4 | access/Mount 编辑之后，Rebinding 的激活规则 | 进入 AwaitingActivation，下一个浏览手势才激活；S3 与 HDFS 一致 | 项目 owner + HDFS owner | WP7 的 registry 协调部分 |
| D5 | FSEvents 绑定方式：手写最小 CoreServices FFI，或引入 crate | 手写最小 FFI（不新增依赖，也不需要 inventory 工作）；若选 crate，按依赖政策评审 | 项目 owner | WP4 的 watcher 部分 |
| D6 | SFTP：认证方式、host key 信任模型、Rust 库选型、Connection 变体 | 认证只支持 vault-static 的私钥（可带口令）和密码，不用 agent 或 ambient config；首次信任须显式确认指纹，之后的变化停止连接并要求核对；库由 WP10a 原型比较后提出 | 项目 owner | WP10a 的依赖采用；WP10b |
| D7 | FTP/FTPS：显式/隐式 TLS、PROT P、是否允许明文与降级、数据通道会话复用、库选型 | 凭证只经已验证的 TLS 发送；不提供降级；明文 FTP 只允许匿名浏览，或者不支持；库由 WP11a 比较后提出 | 项目 owner | WP11a 的依赖采用；WP11b |
| D8 | BrowserPolicy 数值：窗口、resident、pin、Slice、IPC、隔离上限、校准周期 | 由 WP1、WP4、WP5 的原型测量后决定；HDFS 的数值直接沿用 HDFS 契约 | 项目 owner | WP8、WP9 的验收 |
| D9 | 有界磁盘索引的隐私、容量与清理政策 | 后置 | 项目 owner | WP13 |
| D10 | SFTP/FTP 读取 profile 与凭证委托：是否需要类似 HDFS Reader 的独立角色 | 后置；需新的 ADR | 项目 owner | WP12 |
| D11 | 远程湖仓 marker 与 Catalog | 后置；与 [Delta/Iceberg table plan](../TABLE_FORMAT_PLUGIN_PLAN.md) 协调 | 项目 owner | WP14 |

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
- D8 的首版提议值随 CR-1（[ADR-0238](../decisions/0238-revise-storage-browser-contract-v2.md#d8-proposed-runnable-browserpolicy-v1)）提交，状态仍为“提议值，待 owner 复核”；owner 授权评审修复轮通过全量检查后直接合并，不等数值预审。

**2026-10-31 补充**：
- Codex 用量已用完，之后的实现与修复轮改由 Claude 子代理执行；评审与合并流程不变。
- **Local 首屏与 watcher 启动（协调者裁定，WP8）。** 完整设计第 8 节“先启动 watcher，再扫描”的不变量只约束**跟踪基线**，不约束首屏。原因：沙箱外测得 `FSEventStreamStart` 是与 fseventsd 的同步 IPC，单次 0.2–1 s，并行负载下可达 2 s。WP8 把它放在首次扫描之前，使新路径 Local 首屏从 WP7 的 7 ms 变成约 200 ms 至 1 s 以上。现在的做法：
  - 首次扫描立即进行，结果作为普通观察发布；
  - watcher 与首次扫描并行启动；
  - `FSEventStreamStart` 返回 true 之后，以 `CheckpointExpired` 标记已观察子树，由有界的后续 Pass 取得 watcher 启动之后的基线；
  - 在此之前，状态显示 CatchingUp，不声称跟踪；
  - 启动失败与网卷沿用 CR-3。

  测量与测试记录在 `docs/ARCHITECTURE.md` 的 WP8 子节。

## 3. 并行模型

### 3.1 波次

| 波次 | 可同时运行的工作包 | 进入条件 | 退出检查点 |
| --- | --- | --- | --- |
| 0 | WP0、WP3、WP-H0、WP-H0b（4 个 Agent）；owner 同时处理 D1–D7 | 无 | CP0 |
| 1 | WP1、WP2、WP4、WP5、WP6、WP-H1（6 个 Agent）；D6/D7 已通过时可加 WP10a、WP11a | WP0 已合入 | CP1 |
| 2 | WP7（1 个 Agent，关键路径）；WP10a、WP11a 若尚未开始可在此并行 | WP2、WP3、WP4、WP5、WP6 已合入；WP7 另需 D4 | WP7 合入 |
| 2b | WP8、WP9（2 个 Agent） | WP7 已合入；WP9 另需 D2；两者验收需 D8 | CP2 |
| 3 | WP-H2 → WP-H3（HDFS 轨道）；WP10b → WP11b（Connections owner 串行） | WP-H2：WP7、WP-H1、HDFS Stage C/E 前置、D3/D4。WP10b/11b：WP7 与对应的 a 段 | CP3 |
| 4 | WP12、WP13、WP14 | D9–D11 | 各自另立计划 |

**关键路径**：WP0 → WP2 → WP7 → WP8/WP9。最大并行度出现在波次 1：6 个 Agent；若 D6/D7 已决，则为 8 个。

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
```

虚线表示只依赖先行合入的 harness API，不必等对方整个工作包完成。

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

### WP-H2 HDFS 浏览启用（HDFS Stage E 合并点；M）

- **目标**：把 WP-H1 的 Driver 接入 Browser；实现 Mounted Root Check；按 D3 决定是否启用自动校准；按 D4 处理编辑后的重绑定。
- **依赖**：WP7、WP-H1；HDFS Stage C（凭证与保护）以及 Stage E 的其余部分；D3、D4。
- **拥有路径**：HDFS 轨道在 Stage E 中拥有的文件。浏览器侧只使用已冻结的接口。
- **验收**：在一次性的 Hadoop 3.5.0 fixture 上做 native 验收：
  - B25–B30；
  - 该 principal 在 NN audit 中没有 `cmd=open`；
  - 文件 atime 不变；
  - Host 没有建立任何 DataNode 连接。
- **可并行**：WP10b、WP11b。

### WP-H3 Activation / Open As 衔接（HDFS Stage F；S–M）

- **目标**：把浏览器的两种选择意图——“打开此位置当前的对象”和“打开先前观察到的同一对象”——接到 HDFS 的 Activation Observation 与 Open As。浏览器本身不发起任何位置或 token 请求。
- **依赖**：WP-H2；HDFS Stage F。
- **验收**：HDFS Stage F 的 exit evidence；B18 的 HDFS 部分。

### WP12、WP13、WP14（后置）

- **WP12**：SFTP/FTP 读取资格（D10）。
- **WP13**：有界磁盘索引（D9）。
- **WP14**：远程湖仓 marker 与 Catalog（D11）。

三者各自需要单独的计划与 ADR，本文不展开。

## 5. 文件所有权与冲突规则

### 5.1 按波次的所有权

“冻结”表示该波次中任何工作包都不得修改；需要改动时由协调者另行安排。

| 路径 | 波次 0 | 波次 1 | 波次 2 / 2b | 波次 3 |
| --- | --- | --- | --- | --- |
| `crates/prisena-core/src/workspace_root.rs` | WP3 | 冻结 | WP7 | 只经 Browser 接口，不直接改 |
| `src-tauri/src/host.rs` | WP3 | 冻结 | WP7 | 同上 |
| `crates/prisena-core/src/host.rs`（浏览器部分） | WP3 | 冻结 | WP7 | — |
| `crates/prisena-core/src/remote_discovery.rs` | — | WP5 | WP7（只改调用点）、WP9 | — |
| `src-tauri/src/remote_roots.rs` | — | 冻结 | WP9（按 D2） | — |
| `crates/prisena-core/src/connection_registry.rs` | WP3（最小改动） | 冻结 | WP7（订阅 Rebinding 事件） | WP10b、WP11b、HDFS 轨道，三者串行 |
| `crates/prisena-core/src/application_settings.rs` | — | — | — | Connections owner 串行：HDFS（已用 V6）→ SFTP → FTP |
| `crates/prisena-hdfs-nn/` 等 HDFS crate | WP-H0b（只限 `listing.rs` 比较器） | HDFS 轨道 | HDFS 轨道 | HDFS 轨道 |
| `crates/prisena-format-plugin-host/src/candidate_fs.rs` | — | WP4 | WP7（接线） | — |
| `recognition.rs`、`source_authority.rs` | — | 冻结 | WP7 | WP-H3（HDFS 部分） |
| `workspace_browser/contract.rs` 与 wire 根类型 | WP0 | 只能经 CR | 只能经 CR | 只能经 CR |
| `workspace_browser/` 核心文件 | — | WP2 | WP7（接线）、WP8/WP9（policy 各自一节） | — |
| `workspace_browser/sim/` | — | WP1 | WP1（维护） | — |
| `workspace_browser/driver/<source>/` | — | WP4、WP5、WP-H1 | WP8、WP9、WP10a、WP11a | WP10b、WP11b、WP-H2 |
| 新前端文件（reducer、hook） | — | WP6 | WP7（接线） | WP10b、WP11b（状态文案） |
| `src/api/nativeInspectorApi.ts`、`src/workbench/useWorkspaceSources.ts` | — | 冻结 | WP7 | — |
| `src/components/explorer/` | — | WP6 | WP7 | — |
| `src/components/connections/` | — | — | — | Connections owner 串行 |
| `Cargo.toml` / `Cargo.lock` | — | WP4（仅当 D5 选了 crate） | WP10a、WP11a（一次一个） | HDFS 轨道（依赖采用） |
| `docs/ARCHITECTURE.md` | WP0（建分节） | 各 WP 只改自己的子节 | WP7（整合） | 各 WP 只改自己的子节 |
| `docs/HDFS_*.md` | WP-H0 | HDFS 轨道 | HDFS 轨道 | HDFS 轨道 |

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

## 6. Agent 执行规程

### 6.1 开工

1. 在 map issue 中认领工作包，确认依赖已合入、相关决策门已通过。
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
  - 修改 HDFS 的凭证、保护、RPC 白名单或额度；
  - 把秘密、keytab、token、provider handle 或原生 cursor 放进 WebView 类型；
  - 放宽 Tauri capability 或 CSP；
  - 用 Browser Mock 声称 native 已经验证；
  - 把建议写成已实现的事实。
- 跨 WebView 的类型只在 Rust 中定义，TypeScript 由生成链产出，不手写镜像。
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
  - stacked PR 先在集成分支上一起验证。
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
| CP3 | 波次 3 结束 | WP-H2 在 Hadoop 3.5.0 fixture 上通过 native 验收；WP10b、WP11b 的只读浏览试点通过 native 验收；文档已同步：ARCHITECTURE、PRODUCT_MAP、README 中的限制、SECURITY 威胁模型、CHANGELOG | 协议库证明；原生验收 |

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
| 读取 profile | 现有 FD witness | 现有条件读 | 未资格化 | ADR-0226，由 Reader 角色执行 | 后置（D10） | 后置（D10） |

### 8.2 新来源接入模板（SMB、WebDAV、其他对象存储等）

1. **语义**：locator、编码与比较规则、目录实体还是 prefix、链接与特殊项、rename 与替换。
2. **能力**：按 8.1 逐轴填写，并分别注明“协议宣称 / 客户端实现 / 服务端协商 / 应用验收”四者。
3. **认证与信任**：native 凭证入口、原 Binding 关联、每操作授权、端点与证书策略、拒绝降级。
4. **预算与生命周期**：分配前限界；请求、重试和字节统计；取消结算状态机；Quarantined。
5. **同步**：变化来源的语义，或者纯校准；完成证据与 CompletenessBasis。
6. **读取资格**：是否开放；source profile；需要哪些 ADR。
7. **工作包**：拆成两段——Driver 加 harness（a 段）、连接/凭证/UI（b 段），按第 5 节的规则排入波次。

## 9. 风险与回退

- **双轨开关**：WP7 保留旧的 RootSource 路径作为内部开关，直到 Local/S3 parity 通过 native 验收；WP8/WP9 之前自动同步默认关闭。回退就是关闭开关。浏览器没有持久化状态，不需要数据回滚。
- **关键路径风险**：WP2 的规模最大。WP1 提前提供 harness API，可以降低集成风险。
- **HDFS 依赖风险**：WP-H2 受 HDFS Stage B–D 以及 [#814](https://github.com/prisena/prisena/issues/814)、[#804](https://github.com/prisena/prisena/issues/804)、[#788](https://github.com/prisena/prisena/issues/788) 等 gate 的影响，不在浏览器的关键路径上。HDFS 发现启用之前，浏览器对 HDFS 的承诺只存在于设计文档中。
- **决策延迟**：按第 2 节的“决策未定时的默认行为”处理，不阻塞其他波次。
- **已知陷阱**：
  - 共用 Cargo target 会让别的 worktree 的构建冒充本 worktree 的结果，按 6.1 处理；
  - stacked PR 各自通过、合在一起失败，合并前在集成分支上一起验证；
  - 子 Agent 写其他 worktree 会被拒绝，不要通过协调者代写来绕过；
  - Browser 面板的截图可能是过期画面，以 DOM 读取的结果为准；
  - zsh 会把 `$branch:r…` 解析成修饰符，要写成 `${branch}:refs/…`。
