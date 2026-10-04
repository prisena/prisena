# 插件架构复评，2026-10-04

分析基线：`daa73e844f9a17e1c932bdf6d0fe8810a1b8a584`。本轮只做源码分析和方案讨论，
不实施架构改动，不提交、推送或创建 PR。文中“确认”指源码行为；性能影响若未经测量，明确标为推断。

## 1. 总体判断

现有方向适合目前的产品：仓库内可信插件、静态组合、一个 Worker 二进制、每插件一个进程。
主要扩展面是 Inspection Document 和 Query 的 `TableProvider`，插件无需复制 Workbench 或 SQL 执行器。
建议保留这些选择。两轮协同讨论后的首要建议是统一结果摘要与控制传输的大小预算，
其次是元数据表构造成本、共享 Worker 响应测量和插件作者的接口复杂度。
依据：[当前插件契约](../PLUGINS.md)、[ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)。

[2026-10-03 计划](plugin-platform-plan-20261003.md)的九个阶段已合入。
类型化 Function 声明、SDK SessionStore、插件独立目录、通用层级与设置、元数据 SQL 表、
描述符化读写授权、Worker Seatbelt 约束、推送式 Job 通道都是当前实现，不能再作为“待建设”建议。
已有[原生验收记录](plugin-platform-native-acceptance-20261004.md)覆盖本地 Open、Preview、Query、
Generate、取消、Worker 丢失与恢复；远程、多窗口、dark 和 release 包不在该记录内。

## 2. 当前模块关系

```mermaid
flowchart TD
  D[plugin.json] --> G[声明生成器]
  G --> F[前端事实与注册]
  G --> A[每插件 Rust trait 与分发]
  G --> C[Worker factory 表]
  F --> UI[通用 Workbench / Inspection Document / Run]
  UI --> H[引擎无关 Host：授权、准入、监督]
  H -->|控制、结果、描述符通道| W[每插件一个受约束 Worker 进程]
  C --> W
  W --> R[Job runtime 与共享 Query executor]
  R --> A
  A --> P[插件 native adapter]
  P --> S[SDK：SessionStore、源读取、Document 编码]
  P --> L[格式 leaf crates]
  P -->|Document / TableProvider| UI
```

这是职责图；返回 UI 的数据实际经过 Worker 和 Host 的受限传输。
源码入口：[生成器](../../scripts/format-plugins.ts)、[SDK adapter](../../crates/prisena-plugin-sdk/src/adapter.rs)、
[Worker runtime](../../crates/prisena-format-worker-runtime/src/job.rs)、
[前端 authoring 入口](../../src/formats/frontend/documentPlugin.ts)。

值得保留的设计：

- **声明的单一事实来源。** Function class 决定生成 trait、字符串分发、catalog 和授权，
  缺少实现由编译器拒绝。[生成声明实例](../../plugins/formats/csv/native/src/declaration.generated.rs)、
  [声明到 catalog](../../crates/prisena-plugin-sdk/src/plugin_support.rs)。
- **共享执行，插件提供格式事实。** QueryTable 提供表、Revision 和 guard，SQL、只读检查、
  执行计划、终态指标和 Run 由执行器负责。[Query 契约](../PLUGINS.md#query-is-a-runtime-service)。
- **资源所有权明确。** SessionStore 管保留与 owner 释放；已领取结果归 Workbench，Worker 丢失不抹去
  已交付证据。[SessionStore](../../crates/prisena-plugin-sdk/src/session_store.rs)、
  [结果所有权](../PLUGINS.md#results-and-acknowledgement)。
- **源授权与格式解码分开。** Host 交付已打开的描述符，Worker 在约束下读取；源码 Revision 来自同一描述符。
  [授权契约](../PLUGINS.md#bounds-and-authority)。

## 3. 优先机会：元数据 SQL 表的构造成本

**确认：** `RetainedTable::scan` 每次先调用 `build()` 构造全表 RecordBatch，再按 batch size 切片。
它没有使用传入的 filters 或 limit；projection 交给后面的 MemorySourceConfig。
Parquet 的 `pages_batch` 与 `column_chunks_batch` 也先收集全部 subject 引用，再生成所有列。
构造在物理规划期间同步发生：即便只选择少量列，仍先支付整表全部列的成本。
构造过程中不让出，也不合作检查取消；数组不经过 DataFusion MemoryPool。
执行算子的指标不包含这笔规划期成本，因此实际 scan/build 次数与耗时必须直接测量，
不能仅从 SQL 文本或执行指标推断。
依据：[SDK scan](../../crates/prisena-plugin-sdk/src/adapter.rs)（L112–128）、
[Parquet metadata tables](../../crates/prisena-parquet/src/metadata_tables.rs)（L156、L258）、
[注册点](../../plugins/formats/parquet/native/src/lib.rs)（L618）。

上述规划与取消路径见[Query executor](../../crates/prisena-default-worker/src/query_engine.rs)
与[唯一物理规划入口](../../crates/prisena-query/src/lib.rs)。

**影响推断：** 接近已允许的结构上限时，首次结果延迟和临时内存可能明显增加。
“零源 I/O”只指元数据表的行来自 retained evidence，不保证整条 Query 不访问源：
本地仍检查 Revision，远程仍需凭据与执行后的 HEAD。它也不保证零分配或低 CPU；本轮未测量实际增幅。
当前 scan 切片共享原大 batch 的 buffers，因此切成小 batch 本身没有缩小整表构造的峰值。

建议先测 `pages` 的单列 LIMIT、筛选、COUNT、self JOIN、CTE 与 UNION，
使用代表规模和接近实际可保留上限的规模；耗时同时给出 debug 和优化构建的结果。
直接记录 build 耗时、数组字节、实际构造次数、规划与执行耗时、取消延迟；RSS 作补充证据。
源 Revision/凭据/HEAD 成本单独记录。具体探针与语义验收见 §7.2.4。
首选局部优化是按 projection 构造列、保留 MemorySourceConfig；逐 Query memo 单独评估，
流式 ExecutionPlan 延后，避免扩大执行计划与取消语义的改动面。
不要简单地持久缓存整张 Arrow 表，把临时成本变成额外的 Session 保留成本。

验收必须保持 SQL 语义、NULL、物理顺序与 ordinals、Revision guard、只读限制，以及真实计划指标。
任何 filter/limit pushdown 都需要单独证明语义成立，不宣称 unsupported filter 已经被执行。
保留[当前元数据语义](../PLUGINS.md#query-is-a-runtime-service)。

## 4. 后续验证：Job 通道与共享 Worker 的响应

**确认：** Worker 的一个循环先 `report().await`，逐个发送变化的 Job 快照，然后才进入处理请求的 select。
事件缓冲只有 8 条，`send()` 会等待容量。当前 report 已只发送每个 Job 的最新快照，进度按 250 ms 节流。
Host 用专门读线程持续消费并覆盖 watch，不等待 WebView 或 JobEventHub；
Host 请求侧则使用 unbounded queue，pending map 没有自己的显式容量，drop 句柄发送的 release 不等待回复。
依据：[Worker channel](../../crates/prisena-format-worker-runtime/src/grpc/job_channel.rs)（L24、L98、L149、L283）、
[Host channel](../../crates/prisena-format-plugin-host/src/operation/job_channel.rs)（L32、L40、L87、L509）。

因此不能把 WebView 慢消费当作 Worker 事件缓冲背压的直接来源。
Worker 对 admitted Job 有 terminal reservation 约束，Host pending 的上界却仍依赖调用者并发：
被拒的 submit 和重复 control 调用不受 admitted Job 数直接封顶。没有固定数值上界的证明，
也没有生产失控的测量证据；推导细节见 §7.2.2。

更具体的源码成本是 `channel_view` 在全局锁内构造并克隆全部待报告快照，
`finish_success_locked` 在同一锁内计算 private result 的 SHA-256。
Host 的 JobEventHub 又逐个等待凭据解析与 supply，期间不会开始下一轮该连接的观察。
依据：[快照与收尾](../../crates/prisena-format-worker-runtime/src/job.rs)（L915、L2678）、
[JobEventHub](../../src-tauri/src/job_events.rs)（L194）。

先测最大 payload 收尾、cancel/ack/release 突发、多个 Window 与凭据等待：
记录尾延迟、pending/request 峰值和锁内成本。人为暂停读端只说明 Host 整体停顿的失败形态。
现有[通道测试](../../crates/prisena-format-plugin-host/src/operation/job_channel/tests.rs)
已覆盖成功、凭据与取消、drop release、拒绝与断连；本轮没有发现同等规模的背压/公平性测试。

如果测量支持改动，先考虑把摘要移出锁或只为变化的 Job 构造快照。
不先新增 pending 拒绝路径；拒绝 cancel/release 本身会妨碍清理。
拆分请求处理与输出放在最后，因为 submit Ack、release Ack 和最后快照的交错决定连接有效性。
无需恢复 PollJobs 或改成每 Job 一条流。
现有顺序和资源约束见[ADR-0168](../decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)。

调度也是同一验证主题：当前按共享队列顺序寻找可运行 Job，不提供 Window round-robin；
远程 Job 在等待 credentials 前已占用 class slot。它们都是当前明确行为，尚未证明为缺陷。
先测一个 Window 持续排队、另一 Window 单次交互，以及等待 credentials 与本地 Job 竞争，
再决定是否需要按 Window 公平调度或单独的 credential-wait 容量。
默认 Query 并发为 1、执行时限不限；round-robin 不能解决被一个正在运行的长 Query 占住的问题。
依据：[select_launches_locked](../../crates/prisena-format-worker-runtime/src/job.rs)（L2150–2223）。

## 5. 中期机会：让 authoring interface 更集中

**确认：** 现在的“类型化”保证 Function 名称和 class 对应的方法存在，
但 Open/liveRead/generation 仍收到通用 `AdapterJob`，其中包含原始 private bytes 和许多 runtime 字段，
不是每操作的类型化 request。插件 native crate 也直接依赖 contract、runtime、model、DataFusion，
并非只通过 SDK 一条依赖接触这些类型。
依据：[AdapterJob](../../crates/prisena-format-worker-runtime/src/job.rs)（L208）、
[生成 trait](../../plugins/formats/csv/native/src/declaration.generated.rs)、
[CSV manifest](../../plugins/formats/csv/native/Cargo.toml)、[Parquet manifest](../../plugins/formats/parquet/native/Cargo.toml)。

这不违反 engine-free Host 的分层规则，但意味着 SDK 是共享工具集，尚未完全隐藏 runtime 知识。
建议先根据 CSV/Parquet 的实际重复校验，选择一个操作试做 SDK 内部 helper 或 class-specific context：
集中 decode、owner/session/source 的必要检查，减少调用方接触不适用的字段。
若确需操作类型，沿用 Rust wire 类型作为唯一来源，不能在 plugin.json 再维护一套 schema。
不先替换所有 trait，不凭想象建立通用插件框架。

完整插件 authoring 的维护点也比“一个共享编辑”多：自定义 payload 需手工加入 schemas registry，
conformance fixtures 仍在 Worker 的集中驱动里。Open-only 的 csv-probe 证明应按原范围理解。
依据：[加插件清单](../PLUGINS.md#how-to-add-a-format)、
[schema registry](../../crates/prisena-schemas/src/registry.rs)、
[conformance driver](../../crates/prisena-default-worker/src/host_query_tests/operation_conformance.rs)。

低风险方向是提供现有声明到验证命令的清晰 authoring 说明，以及可复用的契约测试 helper；
格式语义 fixture 尽量靠近插件，中央驱动保持 catalog 覆盖检查。
自动生成 schema 注册可在出现更多私有 wire crate 后评估，不现在引入额外注册协议。

## 6. 资源治理、证据与实施次序

当前 result/retention/queue/message 预算是分项会计，不是整个 Worker 或应用的 RSS 上限；
DataFusion/provider 分配、解码器 CPU、scratch disk、已交付 Runs 和 WebView 分配仍有额外成本。
Seatbelt 管可访问资源，不管这些成本。[SECURITY.md](../../SECURITY.md#known-limitations)已明确此限制。

建议把 Worker RSS、scratch disk、Host 和 WebView 的趋势与现有会计值一起测量，先区分增长属于谁。
涉及上限的后续设计必须说明：拒绝新工作、取消 Job 还是终止整个共享 Worker；
终止 Worker 会使该插件所有 Window 的 Session 失效。不能把一个结果只有几百行当作执行内存证据。

**协同复核新增的首要问题：** 控制消息上限为 64 KiB，但 Generation/Query 结果摘要上限分别为
256/128 KiB。未来插件可在 Generation 的单字段上限内产生无法放入终态快照的合法摘要，
而摘要在发布后才构造、校验；超界会结束整个通道，已经发布的输出无法交付其正常终态。
当前 TPC-H 只有至多 8 个短路径输出，没有发现它可触发这一问题。
依据：[控制上限](../../crates/prisena-format-plugin-contract/src/grpc.rs)、
[生成摘要契约](../../crates/prisena-format-plugin-contract/src/generation.rs)、
[快照上限检查](../../crates/prisena-format-plugin-contract/src/failure.rs)、
[生成发布顺序](../../crates/prisena-format-worker-runtime/src/generation.rs)。

推荐用“64 KiB 减去经过证明的外层余量”统一聚合摘要额度，
把 Generation 的候选摘要构造与真实序列化校验移到 publication claim 之前。
超额作为普通 Job 失败清理 staging，不发布、不使其他 Session 丢失。
单字段上限无需盲目降低；两种方案的比较和 G1–G6 验收见 §7.2.3。

| 次序 | 交付 | 决策依据 |
| --- | --- | --- |
| 1 | 统一摘要额度、证明外层余量、Generation 发布前预检；检查 Query/Submit 组合预算 | 处理确定的跨层大小不一致 |
| 2 | 元数据构造微探针与通道观察，含优化构建 | 确认热点、尾延迟和条件式上界 |
| 3 | 按测量选择投影构造、Query 内 memo、摘要移出锁或变化快照集合 | 保留协议与证据语义，独立可回退 |
| 4 | authoring helper 与更本地的 conformance fixtures | 以两个现有插件的重复规则为依据 |
| 5 | Query executor、跨 Window 公平性和整体资源策略 | release/真实进程测量支持后另立设计 |

Query executor 的线程模型已有[2026-10-02 探针](plugin-runtime-probes-20261002.md)，
不应把历史 debug/in-process 测量变成 release 或多窗口结论。
新增覆盖仍采用现有 in-crate 单元测试和按需 ignored 真实进程探针，不新增 CI 或 integration target。
行为变更的验收遵循[Local Acceptance](../LOCAL_ACCEPTANCE.md)，Browser Mock 只证明展示。

有一个可顺手同步的文档事实：
[ARCHITECTURE.md 的 What is not current](../ARCHITECTURE.md#what-is-not-current)
仍称 Channel 的 WKWebView 验收没有记录，而上述 2026-10-04 原生记录已覆盖本地路径。
更新时应链接原记录并保留其未覆盖范围；本报告不制造新的验收。

暂不建议启动第三方插件、WASM、热替换、版本区间协商或独立查询进程。
多源 JOIN 应在产品需求确认后设计，不能用当前单 Session 元数据 JOIN 推导跨格式 Query 已被支持。
这些也是[已执行计划的范围约束](plugin-platform-plan-20261003.md#不做的事)。

## 7. 协同讨论

### 7.1 Worker 独立复核（第一轮）

同一基线，只读源码与契约，未运行新实验；文中数量级是按字段宽度的估算，须由探针确认。
同意 §1 的方向与 §5 的中期判断。主要分歧在 §4 的权重：源码已给通道设定了较紧的外围上界，
Host 读端也不会被应用消费者拖慢，背压更像只需一次确认的假设。同一主题下反而有一个已确定、
§3–6 未列出的契约不一致（7.1.3），它才是“一个 Job 让整个连接失效”的现实路径。
元数据表的成本形状由源码确定，只差量级，可以小步落地。

#### 7.1.1 §3 元数据表：形状已确定，量级待测

- 构造在物理规划内同步发生：执行器只调用一次 `create_physical_plan`
  （[prisena-query](../../crates/prisena-query/src/lib.rs) L205–210），`scan()` 里的 `build()` 不让出。
  构造次数等于优化后逻辑计划（含子查询）中该表的 TableScan 个数：自连接、被引用两次的 CTE、
  UNION 各算一次。它由逻辑计划决定，可以逐次数出并记录，不必说成“取决于物理计划”。
  （第二轮修正：这是对当前执行器路径的源码推断，不能推广为任意 DataFusion 计划的保证；
  报告以探针实测的 scan/build 次数为准，见 7.2.4。）
- Query 在 current-thread runtime 的 biased `select!` 中运行
  （[query_engine.rs](../../crates/prisena-default-worker/src/query_engine.rs) L190、L204–210），
  构造期间观察不到取消。Cancel 的 Ack 不受影响，但 Job 到达 Canceled 至少要晚一次构造。
- 这些数组不经过 DataFusion MemoryPool，用户设置的 `queryEngine.memoryLimitMib`
  （默认不限，[application_preferences.rs](../../crates/prisena-core/src/application_preferences.rs) L21–22）管不到它。
  构造发生在规划期，`DataSourceExec` 的执行指标也不包含它，所以 §3 的“实际执行计划”看不到这笔成本。
  探针应直接计时 `build()` 并取 `RecordBatch::get_array_memory_size()`，RSS 只作旁证。
- **估算：** 发布上限是 500,000 Pages、262,144 Column Chunks、192 MiB retained
  （[open_budget.rs](../../crates/prisena-parquet/src/open_budget.rs) L31–41）。`pages` 约 130 B/行，
  满额一次全宽构造约 60 MB 量级；`column_chunks` 要复制 path、min/max 等字符串，可能更大。
  它是不计入 Session 预算的瞬时副本，每个 TableScan 一份。
- “零源 I/O”需限定为“表的行不读源”。Parquet 的 `query` 总是先 `prepare_reader`
  （[lib.rs](../../plugins/formats/parquet/native/src/lib.rs) L169–191）：本地在执行前后各做一次 fstat；
  远程要先取新凭据，执行后再发一次 HEAD（[source.rs](../../plugins/formats/parquet/native/src/source.rs)
  L341–357、L435–451）。这是 [PLUGINS.md](../PLUGINS.md#query-is-a-runtime-service) 写明的语义，
  不是缺陷；但远程纯元数据 Query 的延迟主要来自凭据与 HEAD，探针应把它们分开记录。

| 路径 | 收益 | 代价与风险 | 意见 |
| --- | --- | --- | --- |
| M0 现状 | 无改动 | 上述成本不变 | 仅当探针显示满额也很小 |
| M1 按投影逐列构造，仍用 MemorySourceConfig | COUNT(*)（空投影）与窄列查询几乎不再构造 | SDK 与 Parquet 局部改动；`scan` 须返回投影后的 schema | 推荐，探针达阈值即做 |
| M2 在 M1 上加本 Query 内的逐列 memo | 自连接、CTE 不重复构造 | 持有时长与现在计划持有批次相同 | 可选，随 M1 |
| M3 增量/流式 ExecutionPlan | 峰值按 batch 计、可取消、进入计划指标 | 自定义算子，须报精确行数统计，计划证据中的算子名会变；执行器本就排空全部行，全表扫描的 CPU 不降 | 推迟 |
| M4 Session 级缓存整表 | 重复查询快 | 瞬时成本变成未计入的保留成本 | 反对，同 §3 |

M1 不改变可见证据：DataFusion 55.1 的 MemorySourceConfig 只显示 partitions、partition_sizes 与 fetch，
用投影后的 schema 和 `projection = None` 建 exec，计划文本不变。统计仍从批次精确计算，
COUNT(*) 预期仍由统计回答，这一点要列为验收项。空投影用零列、带 row count 的 RecordBatch。
建议把 Parquet 现有的 schema 函数与 batch 函数合成“字段、列构造函数、行数”的列注册，
让 schema 只有一个来源；这也是 §5 所说的第一个按类 SDK helper 的具体落点。

#### 7.1.2 §4 Job 通道：上界已由源码给出

（第二轮修正：此标题过强。Worker 侧已报告的 Job 受 admitted Job 的预留封顶；Host 的 `pending`
只有随调用并发增长的条件式上界，不是固定数值，见 7.2.2。）

- Worker 的 report 已经是每个 Job 只发最新值：逐个比较当前快照与上次发送的快照，不排队中间状态
  （[Worker channel](../../crates/prisena-format-worker-runtime/src/grpc/job_channel.rs) L149–174）；
  进度还在 Job 层按 250 ms 节流（[job.rs](../../crates/prisena-format-worker-runtime/src/job.rs) L48、L2793–2863）。
  §4 的“进度只保留最新值”在现有单循环里已经成立，只有引入输出队列后才需要重新保证。
- Host 读线程不等应用：`deliver` 在不跨等待的锁内覆盖 `watch` 值并计数，请求用 unbounded 发送，
  锁内同样不等待（[Host channel](../../crates/prisena-format-plugin-host/src/operation/job_channel.rs)
  L113–129、L190–213、L217–304），现有接收方只做短暂 borrow。WebView 或 JobEventHub 变慢都传不到
  Worker 的 8 条缓冲。“暂停事件接收”只能由测试夹具制造，对应 Host 进程整体停顿，那时其他路径同样停顿。
- 外围上界：每个已接收 Job 占一个 terminal reservation，直到失败、取消或结果被领取、丢弃、过期；
  准入以 `unclaimedResults` 封顶（默认 64，最大 1,024；job.rs L1270、L1311）。一次 report 最多约这么多条快照，
  每条 ≤64 KiB；Host 的 `jobs` 同界；`pending` 不超过并发调用线程数加已 drop 而未得到回复的句柄数。
  同意不把 unbounded 类型当漏洞，也反对再加 pending 上限：满了以后拒绝 release 或 cancel 比排队更糟，
  记录这一推导上界即可。
- 9a 在进程内 debug 构建上测得通道观察延迟中位约 1 ms
  （[ADR-0168](../decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)）。
  可能的尾延迟来自两处确定的源码成本，而不是 HTTP/2 背压。一是每次唤醒，`channel_view` 都在全局 state 锁内
  为每个已报告 Job 生成完整快照，包括克隆 envelope JSON（job.rs L599–648、L915–946）。二是 `finish_execution`
  在 Worker 的异步线程上（`tokio::spawn` 内，L2256–2308）持全局锁计算结果的 SHA-256（L2678；
  结果上限默认 8 MiB、最大 64 MiB），而 Worker 只有 2 个异步线程
  （[grpc.rs](../../crates/prisena-format-worker-runtime/src/grpc.rs) L234–235）。
  **估算：** 这些停顿在数十毫秒级，离 5 s 控制超时很远，值得在探针里计时，不值得先改架构。
- “内部有界输出调度”的风险高于 §4 的描述。Host 把三类快照当协议错误并让连接失效：
  submit Ack 之前的、Release Ack 之后的、已结清之后的（Host channel L258–270、L284–300；
  [PLUGINS.md](../PLUGINS.md#the-job-channel)）。现在的单循环在结构上保证这些交错，拆分后需要逐 Job 的输出状态机。

通道路径：C0 只补压力证据，推荐；C1 拆分请求处理与快照输出，推迟到证据表明 Ack 尾延迟来自 report。
介于两者之间且不改协议的，是只为变化的 Job 生成快照（dirty set）和把摘要计算移出全局锁，按探针结果择一。

调度（同意只验证）：Query 默认并发 1，`queryExecutionSeconds` 默认不限
（[job_policy.rs](../../crates/prisena-format-plugin-contract/src/job_policy.rs) L19、L29），
所以别的 Window 等待的主要原因是正在运行的 Query，而不是队列顺序。Window round-robin 改变不了这一点，
它更接近默认策略和取消体验的问题。远程 Job 等凭据时占 slot 属实，但 Host 从本地 vault 解析，
通常一个观察周期内就应答，15 s 的上限只在 Host 不应答时出现。§4 未提的一处耦合在 Host：
[JobEventHub](../../src-tauri/src/job_events.rs) 每个连接一个循环，L194–195 逐个 await 凭据解析与 supply，
期间该插件所有 Window 的 Job 事件推送都暂停。supply 受控制超时约束，解析本身没有单独超时；列入同一探针即可。

#### 7.1.3 §3–6 未列出的契约不一致：控制消息上界与字段上界

**确认，当前插件不可达。** 控制通道每条消息 ≤64 KiB
（[grpc.rs](../../crates/prisena-format-plugin-contract/src/grpc.rs) L6，两端都按此编解码），
结果快照携带的 envelope 上限却更大：Generation envelope 256 KiB、最多 64 个输出、两段相对路径各 ≤512 B
（[generation.rs](../../crates/prisena-format-plugin-contract/src/generation.rs) L12–17），仅路径就能达到 64 KiB；
Query envelope 128 KiB，且内含 ≤64 KiB 的设置快照（[query.rs](../../crates/prisena-format-plugin-contract/src/query.rs) L22–23）。
超界快照会让 `bound_job_snapshot_event` 失败（[failure.rs](../../crates/prisena-format-plugin-contract/src/failure.rs) L178–198），
`report()` 以 `End::Failed` 结束整条通道（Worker channel L164），Host 随即判定连接丢失，
该插件所有 Window 的 Session 失效。Generation 走到这一步时输出已经发布，终态快照却送不到，
这正是 §4 担心的 publication 与 terminal 丢失。

两侧可达性不同。Query 侧（以及内联私有请求 ≤32 KiB 加设置快照的 Submit）因
[生成器](../../scripts/format-plugins.ts) L198 限制 `querySettings` 至多 16 项而实际不可达。
Generation 的输出数和路径由插件运行时决定，只受契约上限约束，未来插件在契约之内就能触发。
现有 TPC-H 生成至多 8 个短路径输出，远在界内，这不是生产回归。
最小修复：加一个“按契约上限构造最坏 envelope，断言能装进一条控制消息”的契约测试；再在发布前的
`GenerationPlan::validate`（[runtime generation.rs](../../crates/prisena-format-worker-runtime/src/generation.rs) L236–262）
按最大宽度的计数预估 envelope，装不下就以普通 Job 失败结束，或者直接收紧这些常量。
Host 与 Worker 一起重建，收紧不涉及版本兼容。
（第二轮修正：撤回在 `GenerationPlan::validate` 预估的建议，那里只有 output identities；
也不盲目收紧单字段常量。改为统一摘要额度，并在 staging 验证之后、claim 之前对真实候选 envelope 预检，见 7.2.3。）

#### 7.1.4 优先级与第一阶段

源码已确定、无需先测即可陈述的：元数据表每个 TableScan 一次的全宽全高构造（规划期、不可取消、池外、
不在计划指标里）；纯元数据 Query 的源绑定开销；控制消息与字段上界的组合不一致；report 按已报告 Job 数生成快照；
结果摘要在全局锁和异步线程上计算；JobEventHub 逐个应答凭据。只需验证、不应先改架构的：
这些成本在真实与上限规模下的量级、Ack/cancel 尾延迟、跨 Window 等待、RSS 与 scratch 的归属。

| 次序 | 交付 | 依据 |
| --- | --- | --- |
| 1a | 7.1.3 的契约测试与发布前预检（或收紧常量） | 已确定；单个 Job 可使整个连接失效；改动小、可独立回退 |
| 1b | 元数据微探针：计时 `build()`、数组字节、构造次数，在 2–3 个规模上线性外推到上限 | 只差量级；沿用 ignored 测试与[探针脚本](../../scripts/probe-plugin-runtime.py) |
| 1c | 满额单次构造超过建议阈值（50 ms 或 32 MiB）时实施 M1，可带 M2 | 语义、顺序、统计与计划证据不变 |
| 2 | 通道探针：最大并发设置、批量 cancel/release、最大 payload 收尾、凭据任务；记录 Ack 尾延迟与 state 锁持有时间 | 验证推导的上界，不预设改协议 |
| 3 | 有证据时才做：摘要移出锁、dirty-set report，最后才考虑 C1 | 保持 ADR-0168 的交错规则 |
| 4 | §5 的 authoring helpers，列注册可作第一个 | 以 CSV/Parquet 的真实重复为依据 |
| 5 | Query executor 线程、跨 Window 公平、整体资源策略 | 同 §6 第 4 项 |

建议延后：M3、filter/limit 下推、pending 显式上限、Window round-robin、独立的 credential-wait 容量、
每操作类型化 request、schema 注册生成。

（第二轮修正：1b 不做纯线性外推，须实测接近可保留上限的规模；1c 的 50 ms / 32 MiB 只作观察值，
不作自动实施门槛。最终次序以 7.2.6 为准。）

#### 7.1.5 请 Lead 回应

1. 是否把 §4 从并列第一降为第 2 级，把 7.1.3 提为第一项？
2. M1 是否接受“微探针达阈值即实施”，不等完整的 RSS 与压力测量？阈值是否合适？
3. §4 的“给 pending 设置有依据的上界”是否改为“记录推导上界，不加新的拒绝路径”？
4. 7.1.3 选发布前预检、收紧常量，还是两者都做？

（第二轮：四点均已回应，见 7.2.1。）

### 7.2 Worker 第二轮：回应与最终最小方案

Lead 在第二轮接受了 7.1 的大部分判断，并修正了四处。我核对源码后全部接受；7.1 原文保留，
在相应位置就地标注“第二轮修正”。本节仍只做分析，不含实现。

#### 7.2.1 立场汇总

- **接受：**
  1. 把 Generation 结果摘要与控制消息上界的组合不一致列为第一项，并明确：现有 8 个输出的 TPC-H 生成不可达，
     未来合规插件可达，不是当前用户回归。
  2. M1 为首选局部优化。50 ms / 32 MiB 只作观察值；探针须实测代表规模和接近可保留上限的规模；
     构造次数以实测为准。M2 单独评估，M3 与 Session 缓存推迟。
  3. 不新增 pending 拒绝路径，上界表述改为条件式（7.2.2）。
  4. Generation 采用“跨层统一的聚合大小约束 + 发布前真实序列化预检”（7.2.3）。
- **撤回：** 7.1.3 中“在 `GenerationPlan::validate` 按路径预估”的建议。那里只有 output identities，
  没有最终行数与字节数、job policy 和 binding。
- **仍保留两点（不阻塞）：**
  - Query 结果摘要走同一条终态快照，128 KiB 常量（连同其中 64 KiB 的设置快照上限）应在同一阶段与统一额度对齐，
    否则矛盾仍在。Submit 方向（内联私有请求 32 KiB 加设置快照）当前因生成器上限不可达，
    建议同阶段用测试固定，或单列为后续。
  - 构造是 CPU 型代码，而现有探针脚本固定 test opt-level 0。字节数和构造次数与构建档无关，
    但耗时应注明构建档，并至少补一组优化构建的数字。

#### 7.2.2 修正：通道上界是条件式的

- **Worker 侧（确认）：** 已报告的 Job 约等于持有 terminal reservation 的 admitted Job
  （准入以 `unclaimedResults` 封顶，job.rs L1270、L1311），再加上上次 report 之后失败或取消、
  已释放预留但还差最后一条快照的 Job。一次 report 的快照条数随之有界。
- **Host 侧（修正）：** `pending` 与 unbounded `requests` 一一对应，条目来自三处：
  - 每个正在等待回答的调用者一条；
  - 每个句柄 drop 时至多一条不等待的 release（Host channel L509–520）；
  - submit 的等待者已放弃时，读线程补发的 release（L271–280）。

  调用者来自 Tauri 命令的 `spawn_blocking`（如 [src-tauri host.rs](../../src-tauri/src/host.rs) L761）、
  JobEventHub 的凭据 supply（job_events.rs L296），以及丢弃单个结果时新开的线程
  （[prisena-core host.rs](../../crates/prisena-core/src/host.rs) L3136）。调用者的总并发没有显式上限，
  只受运行时 blocking 池等间接约束。被拒绝的 submit、对同一 Job 的重复 cancel 或 credentials 都会占 pending 条目，
  也不受 admitted Job 数封顶。所以这是随调用并发增长的条件式上界，不是固定数值的硬上限。
- **结论不变：** 不加拒绝路径；在文档中记录这一条件式上界，并由探针记录 `pending` 与 `requests` 的峰值。

#### 7.2.3 Generation：统一摘要额度 + 发布前预检

**现状（确认）：** `execute_generation_job` 先完成输出校验和私有结果大小检查
（[runtime generation.rs](../../crates/prisena-format-worker-runtime/src/generation.rs) L449–459），
注释要求所有可失败的核算都在 claim 之前完成（L461–463）。但 envelope 要到 claim 和 no-replace rename 之后才构造
（L476–514）。它的第一次校验在 `finish_success_locked`（job.rs L2570–2618，校验失败即关停 Worker）；
如果装不进一条控制消息，则在 report 时让整条通道失败。envelope 所需的全部输入在 claim 之前都已齐备：
authority 与 Worker binding、job policy 与两个 revision、行数与字节数合计、输出列表。
只有 `output_disposition` 需要按“将要发布”填为 `Published`。

两种判定方式：

| | A 精确测完整候选事件 | B 统一摘要额度 + 最坏外层余量 |
| --- | --- | --- |
| 判定 | 发布前构造候选 `JobEvent(JobSnapshot(ResultReference))`，取 `encoded_len()` | 契约规定“结果摘要额度 = `CONTROL_ENCODED_MESSAGE_BYTES` − 外层余量”，Generation 与 Query 两个 envelope 上限都取这一值；发布前用现有校验器检查候选 envelope 的真实序列化 |
| 依赖 | 外层字段由 runtime 持有（连接 epoch、最终进度、计时等），需新增 `JobExecutionContext` 接口，或复制 `JobRecord::snapshot` 的构造 | 只改契约常量和 `execute_generation_job` 中的步骤顺序；Host（`fetch_result` 与 `valid_result_reference`，[operation.rs](../../crates/prisena-format-plugin-host/src/operation.rs) L989–996、L1893–1905）与 Worker 的校验自动一致 |
| 一致性 | Host 的 256 KiB 与 128 KiB 常量仍须另改，否则矛盾仍在 | 只剩一个额度，矛盾消失 |
| 精度 | 精确到当前 id 长度 | 偏保守；外层最坏约 2 KiB（估算） |

**推荐 B。** A 省下的只是几 KiB 余量，却要跨 adapter 边界取 runtime 的快照字段，而且 Host 常量照样要改。
B 复用 `validate_generation_result_envelope_v1` 中真实的 `serde_json` 序列化，改动面最小。

实现 seam（待授权）：

1. 契约：在 [grpc.rs](../../crates/prisena-format-plugin-contract/src/grpc.rs) 旁定义外层余量与结果摘要额度，
   `MAX_GENERATION_RESULT_ENVELOPE_BYTES` 与 `MAX_QUERY_RUN_ENVELOPE_BYTES` 都从它派生。
   保留 64 个输出、512 B 路径等单字段上限，由聚合额度先行约束。
2. 余量证明：在 job.rs 的测试里用生产的 `JobRecord::snapshot` 构造成功终态快照。所有外层字段取契约允许的最大宽度
   （id 128 B、epoch 96 B、进度字段 64 B、u64 取最大值等），envelope 恰好等于额度，断言 `bound_job_snapshot_event` 成功；
   超出 1 字节的 envelope 被校验器拒绝。生产代码构造 `JobSnapshot` 与 `ResultReference` 时用的是不带 `..Default`
   的完整字面量，新增 proto 字段会迫使生产构造更新；同时必须更新最大宽度的测试夹具，
   不能把编译通过当作新字段余量已被证明。
3. Worker runtime：把 envelope 构造移到 L459 之后、L472 之前；用 job 与 authority 的身份调用校验器，并比较 policy
   与 revision；失败走 `cleanup_after_failure`。claim 与 rename 成功后只返回这份已校验的 envelope，
   发布之后不再有新的可失败步骤。
4. `finish_success_locked` 中的校验保留为后备，只拦截真正的不变量破坏，行为不变。

失败语义：

- **claim 之前超额：** 普通 Job 失败（建议沿用 `resultTooLarge`，subject 标明 generation result）。
  staging 被清除，目标名不存在，`generation_output_disposition` 为 `NotPublished`；
  通道照常工作，Worker 不关停，其他 Window 与 Session 不受影响。
- **claim 或 rename 失败：** 保持现状。
- **已发布之后：** 不新增失败路径，不会把已发布的输出报成失败。后备校验若被触发，说明 adapter 或 runtime
  违反了不变量，仍按现状 fail-stop，并如实报告 `Published`。

验收（待实现时）：

- G1：上面第 2 步的余量证明测试。
- G2：合规但超额的计划（如 64 个输出、长路径）在 claim 前失败；staging 已清除，目标不存在，disposition 为 `NotPublished`。
- G3：恰好在额度内的计划正常发布，返回的 envelope 与发布前校验的一致。
- G4：用 Host 的[通道测试夹具](../../crates/prisena-format-plugin-host/src/operation/job_channel/tests.rs)验证：
  超额 Generation 只得到一条普通失败快照，同一连接随后提交的 Job 照常完成，连接保持 live。
- G5：Host 对超出额度 1 字节的 envelope 仍按协议错误处理，所用常量与 Worker 相同。
- G6：现有的 cancel fence、rename 冲突、staging 清理等 Generation 测试全部通过。

不做：不盲目降低单字段常量；不把摘要移到 bulk lane（只有未来插件需要超过单条控制消息的摘要时才评估）。

#### 7.2.4 M1：探针与语义验收

探针用 ignored 单元测试，沿用[探针脚本](../../scripts/probe-plugin-runtime.py)，不新增 CI 或 integration target：

- **规模：** 一组代表规模（典型文件的 Page 与 Column Chunk 数），一组接近实际可保留上限的规模，
  即默认 Open 预算下能成功保留的最大 Page 数，目标靠近 500,000，并记录实际 retained bytes。不做纯线性外推。
- **指标：**
  - 每张表每次 `build()` 的耗时与 `get_array_memory_size()`，字节数另报为占 Session retained bytes 的比例；
  - 每个 Query 实际的 scan/build 次数；
  - 规划与执行的分段耗时；
  - 构造期间到达的取消到 Job 变为 Canceled 的延迟；
  - Run 的计划证据与 `tables`；
  - 远程纯元数据 Query 的凭据与 HEAD 耗时，单独记录。
- **查询形状：** `count(*)`、单列加 `LIMIT`、`SELECT *` 加 `LIMIT`、按 `row_group` 聚合、
  `WHERE row_group = … AND column = …`、自连接、引用两次的 CTE、`UNION ALL`、字符串较多的 `column_chunks`，
  以及 `information_schema.columns`（应为零构造）。
- **构建档：** 注明 profile；耗时至少补一组优化构建。

决策：数字交 Lead 与维护者判断是否授权 M1，不设自动门槛。M2 依据自连接、CTE、UNION 的实测重复构造次数和单次成本单独评估。

M1 的语义验收（实现时，用新旧 provider 对同一 SQL 语料比对）：

- 结果逐行相同：物理顺序、ordinals、NULL（未声明的读数为 NULL）、类型与可空性。语料覆盖投影换序、重复列引用、空投影、
  表达式、自连接、CTE、UNION、IN/EXISTS 子查询、ORDER BY 加 LIMIT、GROUP BY。
- `information_schema.columns`、Run 头的 `tables`、代表查询的计划证据文本都不变；`count(*)` 的物理计划与现状一致。
- Revision 语义不变：Open 之后源文件变化时，纯元数据 Query 仍以 `sourceChanged` 失败。
- 只读准入、被拒语句不触发构造、构造 panic 记为引擎失败等现有测试照旧通过。
- 每条语料的构造次数与字节数不高于现状；窄投影和空投影应明显下降。

#### 7.2.5 通道压力、持锁与凭据串行：观察方案

全部使用已有的进程内夹具与 ignored 测试，只观察，不预设改协议：

- **并发与突发：** 把 class 并发与 `unclaimedResults` 调到允许上限，大量 Job 按 250 ms 节流上报进度，
  同时多线程突发 cancel、acknowledge、release。记录各请求 Ack 的 p50、p99 与最大值，事件速率与字节数，
  以及 Host `pending`/`requests` 的峰值。
- **持锁：** 结果取 `resultPayloadMib` 的最大值。终态快照已有的 `worker_timing.finalization_micros`
  覆盖了 `finish_execution` 的收尾（含等锁时间、摘要计算与 envelope 校验），可作现有代理指标。
  它不是精确的锁持有时间；若需区分等锁和锁内耗时，使用测试内计时。
  report 生成快照的成本也用测试内计时测，或按“待领取结果数对 Ack 延迟”间接测。
- **凭据串行：** 给 JobEventHub 一个延迟可配的假 `JobCredentials`，在同一连接上放 K 个远程 Job 和 1 个本地 Job，
  记录本地 Job 事件推送的延迟。
- **跨 Window：** 用 lifecycle adapter 的 `holdMillis` 模拟长 Job，测另一 Window 单个 Job 的等待；
  另测远程 Job 等凭据时与本地 Job 争 slot。
- **人为停读（仅测试）：** 只用来记录 Host 整体停顿时的失败形态，不作为生产场景。
- **参照：** 控制超时最小可配到 1 s（[job_policy.rs](../../crates/prisena-format-plugin-contract/src/job_policy.rs) L39），
  它是会让连接失效的硬预算；150 ms 的观察周期是体验参照。只有尾延迟接近这些预算，才进入第 3 阶段。

#### 7.2.6 最终分阶段建议

| 阶段 | 交付 | 授权前提 |
| --- | --- | --- |
| 1 | 7.2.3：统一结果摘要额度、余量证明测试、发布前候选 envelope 预检，以及 G1–G6；同阶段对齐 Query envelope 常量，Submit 方向以测试固定（可选） | 实现授权 |
| 2 | 7.2.4 的 M1 探针与 7.2.5 的通道观察，只新增 ignored 测试 | 探针授权，不改生产行为 |
| 3 | 依据第 2 阶段的数字逐项决定：M1（含语义验收）、M2；摘要计算移出锁或 dirty-set report；C1 放在最后 | 逐项授权 |
| 4 | §5 的 authoring helpers；若采纳 M1，列注册作为第一个 | 以 CSV/Parquet 的真实重复为依据 |
| 5 | Query executor 线程、跨 Window 公平、整体资源策略 | 另立设计 |

继续推迟：M3、Session 缓存、filter/limit 下推、pending 显式上限、Window round-robin、独立的 credential-wait 容量、
每操作类型化 request、schema 注册生成。

#### 7.2.7 产品决策与剩余争点

现在没有必须由用户拍板的产品决策，以上各项都可以按工程推荐推进。将来可能需要产品判断的只有两项，
都以证据为前提：第 2 阶段若显示跨 Window 等待明显，才需要决定 Query 的默认并发与执行时限；
未来若有插件需要超过单条控制消息的 Generation 摘要，才需要决定是否把摘要移到 bulk lane。

第一轮仍有两个不阻塞的范围问题：第 1 阶段是否同时对齐 Query envelope 常量，并以测试固定 Submit 方向；
第 2 阶段的耗时是否要求补一组优化构建的数字。Lead 的最终决定见 §7.3。

### 7.3 Lead 收敛与最终结论

已核对两轮 Orca Worker `developer` 的终态报告与引用源码；讨论完成。
§3、§4、§6 已根据复核改写，§7.1 保留第一轮观点及纠正，§7.2 保留方案比较。

- 第 1 阶段同时对齐 Generation 与 Query envelope 的聚合预算；
  Submit 也加组合编码边界测试，覆盖 inline request、settings 与外层元数据。
  settings 的独立上限与整条消息额度分别说明，不能仅靠每插件至多 16 个设置保证未来契约一致。
- 第 2 阶段要求至少一组优化构建的耗时；debug 数字用于定位，不能单独决定 CPU 优化的优先级。
- 外层约 2 KiB、单次构造约 60 MB、50 ms/32 MiB 均是估算或候选观察值，
  本轮没有测量，不把它们当已证实的数字或自动实施门槛。
- 最大宽度测试必须覆盖实际序列化和完整 protobuf event；纯 JSON 大小或编译器的穷尽字段检查不能代替余量证明。
- `finalization_micros` 可观察收尾总时长，精确等锁/锁内成本须在测试中拆开计时。

本轮推荐实施顺序以 §6 为准；没有必须现在让用户选择的产品方向。
当前交付为分析报告，后续代码实施与新的验收不属于本轮已完成工作。

## 8. 本轮验证范围

本报告通过源码与当前契约交叉核对，并与 Orca Worker `developer` 完成两轮方案讨论。
未运行新的性能实验或原生 GUI 验收，也未修改实现、依赖、生成输出或现有验收记录。

本轮轻量验证通过：`bun run format-plugins:check`（8 个生成输出一致）、
`bun run plugin-imports:check`、`bun test tests/format-plugins-generator.test.ts`
（12 pass，181 assertions）。最终报告另检查全部本地链接目标和 whitespace。
