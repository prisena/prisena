# 可观测性方案 A 的对立面审查，2026-10-05

本文审查[方案 A](observability-design-20261005.md)，给出事实核对、契约冲突、安全与开销问题，以及每个争议轴上的立场；参考了[方案 B](observability-design-b-20261005.md) §11 的分歧，但结论独立核对。不是第二份方案，不修改 A、B 或[对比草稿](observability-design-comparison-20261005.md)，不改代码、依赖或默认值。
仓库事实取自 `fe53be59`（#596）。Tauri、`tracing-subscriber`、DataFusion 的行为直接读本机 cargo registry 中锁定版本的源码（`tauri 2.11.5`、`tauri-runtime-wry 2.11.4`、`datafusion 55.1.0`；`tracing-subscriber` 不在锁文件，读 0.3.23）。WebKit 与工具生态凭已有知识核对，没把握的列入 §8。
严重度：**阻断**＝按 A 原文实施会违反已定底线（默认关闭、有界、无数据、不改 Job 结果、不新增权限、无遥测）或仓库契约；**重要**＝会改变结论、范围或依赖决策；**次要**＝事实或表述修正。

## 0. 总评与所有者应优先决定的事

**一句话总评**：A 调研面广、底线意识正确，V1 现状大体准确；但按原文实施会在三处越过已定底线（Worker 段搭 `JobSnapshot` 撞 64 KiB 控制消息预算，可让连接失败；默认包的日志带出含用户名的路径；L1/L2 把录制扩成数据通道），而且把 `tauri/tracing` 当成纯观测开关，又以不成立的理由否掉“扩展 V1”，转而引入 `tracing-subscriber`、新 crate 与全局订阅器。方向可取，架构要大改。

A 做对的：沿用 V1 的闭合词汇与安全标识符、各 realm 用自己的单调时钟、导出经 `NSSavePanel` 且 WebView 不给路径、不用托管遥测；WebKit 能力表与 V1 实测一致；Plans ▸ Profile 保留为 Query 指标的权威来源；§10 的决定清单完整。

所有者应优先决定的三件事：

1. **导出包是否严格 data-free，release 是否提供采集入口**：删掉 L1/L2 与自由文本日志（B2、B3），还是改变“无数据”底线；release 入口要先过哨兵测试与 SECURITY.md 隐私条目（S6）。
2. **门面与依赖**：引入 `tracing` + `tracing-subscriber`（插件代码直接打 span，可接生态），还是在 V1 闭合枚举上扩出类型化记录（零新依赖，插件要经 SDK 钩子上报）。
3. **Worker 深层数据通道**：独立 datagram FD（推荐）、scratch 文件或控制 lane 字段（不可行，B1）；三者都要写 ADR，前两者都改 Worker 的启动契约。

## 1. 阻断级发现

**B1 · A §5.3「Worker 段上报」· 阻断**
- 问题：每段 ≤16 KiB 的 `TraceSegment` 在“每 Job 终态”搭 `JobSnapshot` 发出。Query 与 Generation 的终态快照正是携带结果 envelope（至多 60 KiB）的那一条，两者相加放不进一条控制消息。
- 证据：
  - `CONTROL_ENCODED_MESSAGE_BYTES = 64 KiB`、`RESULT_SNAPSHOT_RESERVE_BYTES = 4 KiB`（`crates/prisena-format-plugin-contract/src/grpc.rs:6,13`）；生产代码构造的最宽结果快照实测 63,149 B，只剩 2,387 B（[后续计划](plugin-platform-followup-plan-20261004.md)第 1 阶段余量表）。
  - `the_widest_result_snapshot_fits_one_control_message`（`crates/prisena-format-worker-runtime/src/job.rs:6512`）穷尽解构 `JobSnapshot`，新字段须带最宽值进夹具。
  - 放不下时 Worker 先删 diagnostic detail，仍放不下就以 `ResourceExhausted` 结束通道，Host 判连接失败（`docs/PLUGINS.md:1303-1308`，ADR-0168 Failure）。
- 后果：
  - 开着采集跑一个大 envelope 的 Query，同一连接上的所有 Job 失败，违反 A §1“诊断失败不能改变任何 Job 结果”。
  - 快照只在变化时推送，“显示 Job 已结束且无结果可取的快照是最后一条”（`docs/PLUGINS.md:1219-1220`）：ack/discard 之后和 bulk lane `FetchResult` 的 Worker 侧 span 没有载体；启动、Hello、cohort 调度等进程级 span 不属于任何 Job。
  - 每 250 ms 的强制推送会让 V1 `nativeWatch` 的 `readings` 计数随采集开关变化（`src-tauri/src/job_events.rs` 的 `apply` 对每个推送 `readings += 1`）。
- 建议：不搭 `JobSnapshot`（通道选择见 §7）。若坚持，段只能进非结果快照、≤约 2 KiB，写明“先丢段、再按 ADR-0164 丢 detail”的次序并更新 G1 夹具。

**B2 · A §5.3「日志」与 §5.5 包内容 `log.txt` · 阻断**
- 问题：把 `eprintln!` 改为 `tracing` 事件并把最近 2,000 条放进**默认 L0** 包，会带出任意错误文本与含用户名的绝对路径。
- 证据：
  - Host 每次启动都打印 `described format Worker {可执行文件绝对路径} (build …)`（`crates/prisena-format-plugin-host/src/description.rs:281-285` → `src-tauri/src/format_plugin_runtime.rs:122`），开发构建和装在 `~/Applications` 的包都含 `/Users/<name>`；Worker 启动失败消息同样带路径（`supervision.rs:180-184`），`availability.rs:898` 打印任意 failure message。
  - ADR-0164 明确拒绝“通用错误字符串转发”，`docs/PLUGINS.md:1309` 写明 performance logs 不带 diagnostic message。
  - 若 filter 放行 `tauri` 目标，Tauri 的 `tracing::error!` 会输出 `__TAURI_INVOKE_KEY__`（`tauri-2.11.5/src/webview/mod.rs:1749-1753`）和数据目录路径（同文件 :403、:416）。
- 建议：导出包不含自由文本日志；需要的只收闭合词汇事件（code、subject、计数）。加端到端哨兵测试：用含哨兵的路径、文件名、SQL 字面量跑一次采集，扫描整个导出包（含 `$HOME`）零命中；A §8 只测“段拒绝路径”，覆盖不到这里。

**B3 · A §4.3、§5.6 的 L1/L2 · 阻断（除非所有者改底线）**
- 问题：A §0.1 自称“保留 V1 的三条底线：不含源路径、SQL、值、原始错误”，§4.3 又允许 L1 勾选文件名、SQL、计划文本，L2（debug）含完整路径。B §11 指出的冲突独立核对成立：计划文本带 SQL 字面量与列名（Parquet scan 用常量 `BOUND_FILE_LOCATION`，不带源路径，`plugins/formats/parquet/native/src/source.rs:586`，但字面量就是值），属于 V1 拒收的内容（`docs/research/plugin-performance-diagnostics-v1.md` Record contract）。
- 判断：这不是实现细节，而是把录制扩成数据汇报通道；包对用户不透明，常附在公开 issue 上。建议包严格 data-free；SQL/计划只在本机界面显示、由用户自行复制（Plans ▸ Raw 已可复制）。L2 对开发者价值低（stderr 已可见），直接删去。

## 2. 事实核对

核对无误的：§2.1 各文件的职责、render probe 的 8 个挂起与 10 s 过期、Host 2,048 行共享上限与 `truncated`、四个 native 阶段、Worker 经 `JobSnapshot.worker_timing` 自报两段、词汇在 `crates/prisena-core/src/host_api.rs:1592-1733` 定义并生成、P02 的 +11.5 ms（约 0.8%）；`tracing 0.1.44` 在锁文件中且仓库代码零使用；描述符摘要由 `crates/prisena-format-plugin-contract/build.rs` 按 protoc 33.4 钉住；Tauri 锁定 2.11.5、CSP 为 `null`；§3.4 的 WebKit 表与 V1 实测（整数毫秒、64 个 Job 无 `longtask`）一致。需要修正的：

- **F1 · §3.3、§5.3、§9 阶段 1 · 重要**：“新 crate 与新依赖都要过 `format-host:check`”与门禁实际不符。`scripts/check-host-graph.sh:17-18,44` 只拒绝 engine crate 和白名单外的 `prisena*` workspace 包，不看第三方依赖与版本；新的 `prisena-diagnostics` 进入 Host 图会被直接判为违规。要么明说修改白名单（它承载 ADR-0144/0155 的 engine-free 规则），要么把代码放进 Host 与 Worker 已共用的 engine-free crate（`prisena-format-plugin-contract`）。依赖本身按 AGENTS.md 验证矩阵的 “Dependency or lockfile” 行审查，并写 ADR。
- **F2 · §3.2、§5.3、§6.3、§10.5 · 重要**：`tauri/tracing` 不是“开销待测”的观测开关（对比草稿称其“低风险可选”，不成立）。源码显示：
  - (a) IPC span 全是 `trace_span!`（`tauri-2.11.5/src/ipc/protocol.rs:41,73,79,191,312`），A 的 `tauri=info` 会把它们全部滤掉，§6.3 的 `ipc.*` 采不到。
  - (b) 放行到 TRACE 后，字段就是请求体 `request` 与完整响应 `response = v` / `format!("{v:?}")`（`protocol.rs:65-71,87-104,195,352-368`），即 SQL、路径与结果；`fetch_format_job_result` 的 Raw 响应（payload 至多 64 MiB）会被 Debug 格式化成字符串。
  - (c) `span.record("request", serde_json::to_string(..))` 的参数在 span 未启用时也求值：编进 feature 后每次 invoke 多一次请求体序列化，关闭态不是零成本。
  - (d) `tauri-runtime-wry` 在 `tracing` 下把 `eval_script` 改成经 channel 等主线程执行完再返回（`tauri-runtime-wry-2.11.4/src/lib.rs:1838-1851,3764-3771`），而 Tauri Channel 推送就是 `webview.eval`（`tauri-2.11.5/src/ipc/channel.rs:156-188`），于是 Job 事件推送会阻塞 tokio 线程直到主线程空闲。
  - (e) `ipc/channel.rs` 没有任何 span，“Channel 消息有 span”不成立。
- **F3 · §6 与 V1 阶段的对应 · 重要**：`PluginPerformanceStage` 有 43 个阶段（`src/api/pluginPerformance.ts:47-59`），§6 只对应约 21 个。未对应：`retained*` 11 个（`src/workbench/pluginRetention.ts:101-133`，Workbench 持有的 Session/Tab/Run/字节/lease）、lane 累计 4 个、`firstJobReading`、`terminalObserved`、`renderProbeExpired`、`frameApiSupport`、`frameGapMax`、`truncated`；`dataPreview`/`metadataPreview` 操作也不在三条链路里。它们多是计数或瞬时值，“span 关闭时投影”产生不了，`RecordProjectionLayer` 的“向后兼容”因此不成立。
- **F4 · §5.4「结果解码」、§6.1 #17 · 次要**：`jsonDecode` 只有 `TextDecoder` + `JSON.parse`（`src/api/formatOperation.ts:433-439,478-489`）；生成校验器在 `pluginDecode` 里（`decodeOpenDocument` → `validateOpenDocumentResultV1`，`src/formats/frontend/documentModel.ts:567-568`）。“大文档的校验耗时完全不可见”不成立；该拆的是 `pluginDecode`（校验 / 模型构造）。
- **F5 · §6.1 #4 · 次要**：`--describe` 在应用启动时执行一次（`src-tauri/src/format_plugin_runtime.rs:96-118`），不在冷 Open 路径上。
- **F6 · §2.1 · 次要**：WebView 单例 `new PluginPerformanceLog()` 的容量是 1,024（`src/api/pluginPerformance.ts:107,173`），2,048 是类的上限；flush 不只在 Query 后，Open、Preview 与每个渲染探针结束都会 flush（`src/api/nativeInspectorApi.ts:493,1114,1212,1232`，`src/api/pluginRenderPerformance.ts:145`）。
- **F7 · §2.2、§3.6 · 次要**：“没有进程资源采样”已过时。#594 起 `crates/prisena-default-worker/src/host_policy_probes.rs` 用 `proc_pid_rusage(RUSAGE_INFO_V4)` 读 footprint、生命周期峰值与线程数，并实测 CPU 时间单位是 Mach 绝对时间而非纳秒（Apple Silicon 上不等价）。`ResourceSampler` 应复用它；A 写“CPU 时间”时没提这个单位陷阱。
- **F8 · §2.2 · 次要**：“无法回答 Worker 完成到 WebView 看到终态之间去了哪里”言过其实：ADR-0168 9b 的探针已测得 adapter 返回到 WebView Channel `completed` 中位 0.87 ms（21 样本）。
- **F9 · §3.3 · 次要**：`reload` 不是 `tracing-subscriber` 的 feature，而是 `std` 下的模块；`env-filter` 带入 `matchers`、`regex-automata`、`thread_local`，`registry` 带入 `sharded-slab`（Host 图目前没有 `sharded-slab`、`thread_local`、`matchers`）。只需 `prisena=trace|off` 时，用 `filter::Targets` 加 `default-features = false`（避开 `tracing-log`、`fmt`、`ansi`）即可。
- **F10 · §2.2「约 20 处 `eprintln!`」· 次要**：数目对，但 7 处在 `prisena-schemas` CLI、3 处在测试、2 处是 V1 发射器本身；Host 运行时日志点只有约 5 处，撑不起“需要日志门面”的论证。
- **F11 · §0.6 · 次要**：`tauri.conf.json` 与 `Info.plist` 是 26.0，但 `app:build` 合并的 `src-tauri/tauri.bundle.conf.json` 写 `11.0`。回退以运行时 `supportedEntryTypes` 为准即可，不宜断言“最低 26.0”。
- **F12 · §9 与仓库惯例 · 重要**：
  - (a) 本仓库近期 ADR 都与实现同一 PR 落地（ADR-0164 至 0169 分别随 #557、#579–#582、#596 引入），正文不可变；A 第 0 阶段先接受 ADR，第 1、2 阶段若发现须改（如 B1）只能另写 supersede。
  - (b) 第 3 阶段同时含新 Tauri 命令、菜单、Status Bar、导出与 V1 迁移；按 AGENTS.md 验证矩阵，命令变更须全量检查加原生冒烟，“写明未做”不够。宜拆成“WebView 仪表（无新命令）”与“采集会话与导出（安全边界）”。
  - (c) 新建 `docs/DIAGNOSTICS.md` 会与 `docs/PLUGINS.md`「Shutdown and diagnostics」重复所有权，须同时改 AGENTS.md 的文档同步表。
  - 符合惯例的部分：不加 CI、pre-push 或 integration-test target，真实进程测试写成 ignored（第 2 阶段），依赖与锁文件同 PR 审阅。

## 3. 架构与契约

逐条 ADR：0155 决定 7（无 JSON-in-JSON）见 C5，决定 8 与 `domain.md` 的写 ADR 条件见 C4；0163（结果所有权与 ack）无冲突；0164 与 B2、B1 的删除次序冲突；0165 无冲突（`source.open` 只记时长与字节，路径不进 span）；0167 对协议路线成立、对 scratch 路线见 S1；0168 即 B1；0169 的排队语义见 §6.2。

- **C1 · §3.7「把 V1 记录直接扩成更多字段」· 重要**：拒绝理由“扁平记录无法表达嵌套与并发”不成立。Chrome Trace 的 `X` 事件本身就是扁平记录（`ts`、`dur`、`pid/tid`），嵌套由同一 tid 上的时间包含推出。V1 记录加上 realm 内起点、父阶段与窗口序号，就能在导出时投影成 `X` 事件；闭合词汇已由 Rust 枚举定义并生成（`host_api.rs:1632`），类型系统保证闭合。A 的过滤器只放行 `prisena=trace`，第三方 span 本就关闭，引入 `tracing` 生态在导出包里几乎没有收益。这条决定了 §10.1 的依赖问题该怎么问：先评估零依赖的“V1 扩起点”，再谈 `tracing-subscriber`。
- **C2 · §5.1、§5.2「WebView 是一个 realm」· 重要**：实际有多个窗口 realm：`main`、`prisena-window-*`（`src-tauri/capabilities/default.json`）、`prisena-editor-*`（`editor-window.json`），各有自己的 `performance.timeOrigin`、缓冲、帧循环与 HUD；#596 原生验收就跑了两个 owning Windows。V1 记录没有窗口字段，A 继承了这个盲点。段、时钟配对、HUD 都要按窗口，事件加窗口序号，不导出窗口标签（标签是 Host 的授权依据，`SECURITY.md:290`）。
- **C3 · §5.2、§5.3 控制信令 · 重要**：A 提到向每个 Worker 发“采集开始”并配对时钟，却只把 `TraceSegment` 字段计为协议改动。Worker 懒启动（采集中途才起）、Retry 重启（新 epoch）需要在 startup request/Hello 或另一通道上携带“采集中”与配对；Host 还要向各窗口发“开始/冲刷”。这些都是 proto 或 Tauri 事件契约，应计入 ADR-0170 与阶段范围。
- **C4 · §9 阶段 0 的 ADR-0170 · 重要**：依赖钉版本、导出与脱敏（安全边界）、release 采集入口（产品范围）、Worker→Host 诊断通道（进程边界）都符合 `docs/agents/domain.md` 的写 ADR 条件，范围本身恰当；但 Chrome JSON 的选择（可逆的离线导出格式）、菜单文案、HUD 形态属于 owning doc 与 `CHANGELOG.md`，不该进 ADR。ADR 应随第一个不可逆改动（依赖或通道）的 PR 落地（F12）。
- **C5 · §5.4 `submit_trace_segment` · 次要**：若沿用 V1 的 `snapshotJson: String`（`src-tauri/src/plugin_performance.rs:268`），就是 ADR-0155 决定 7 移除的 JSON-in-JSON；改用生成的类型化请求或 raw body，大小检查放在反序列化之前。
- **C6 · §5.5「`PRISENA_TRACE_PLUGIN_PERF=capture`」· 次要**：Host 只看变量是否存在（`plugin_performance.rs:26`），`=capture` 也会打开 V1 stderr 模式，现有脚本设 `=1` 时语义又变模糊。用独立变量。
- **C7 · §5.4 HUD 的数据通路 · 重要**：HUD 从 WebView 自己的环读摘要，却要显示 Host dispatch、Worker execute 与三进程 footprint，这需要一条 A 未列出的 Host→WebView 推送契约（新事件与生成类型）。Host 发给 WebView 的能力目录明确 “no paths or process ids”（`docs/PLUGINS.md:1132-1134`）；A §3.6、§7 又说 WebContent pid 只在开发脚本里取、不进产品代码，HUD 却要显示 WebContent footprint，自相矛盾。

## 4. 安全与隐私

成立的部分：经 `NSSavePanel` 写出、WebView 只发意图不给路径，与 V1 一致；新增的应用命令不需要改 capability（`src-tauri/build.rs` 是无 app manifest 的 `tauri_build::build()`）；协议路线下“Seatbelt profile 不变”成立。不成立或缺失的：

- **S1 · §5.3 scratch 备选 · 重要**：A 只说它“依赖 scratch 生命周期”。ADR-0167 允许 Worker 写自己的 scratch；但被攻破的解码器可以在 scratch 里放一个指向任意 Host 可读文件（如 `~/.ssh/…`）的符号链接，未受限的 Host 若跟随链接读取，就会把该文件打进用户要公开附上的包。选这条路就必须描述符相对、`O_NOFOLLOW` 打开并 `fstat` 校验普通文件（设置文件已这样做，`docs/APPLICATION_SETTINGS.md` 存储一节），Host 还得经 Hello 学到 scratch 路径（又是协议改动），ADR-0167 “崩溃留下空 scratch 目录”的结论要改写。它唯一的长处是 Worker 崩溃后数据仍在。
- **S2 · §5.2 `args`、§5.5 包内容：A 没看到的泄露路径 · 重要**：
  - Job 关联 id：Host Job 句柄是 144 位随机私有标识 `job-handle-<36 hex>`（`crates/prisena-core/src/host.rs:2563,5082`），事后被利用的风险低，但 V1 研究记录提交前都把 Job/epoch 换成序号（V1 文档 “replace the opaque epoch with one local ordinal”）。epoch 是 `epoch-<计数>`（`crates/prisena-format-plugin-host/src/supervision.rs:795`），风险低。
  - 日历时间：A 把 `ts` 换算成 Unix 微秒、文件名带日期时间；另外 V1 retention 的 `attemptId` 形如 `retention.<Date.now() 的 36 进制>.<随机>`（`src/workbench/pluginRetention.ts:115`），即使删掉时间字段，id 里仍带毫秒级日历时间。
  - PID：A 的 `pid` 用真实 Host/Worker pid；Host 发给 WebView 的能力目录特意不含 pid（`docs/PLUGINS.md:1134`），导出包应同样处理。
  - Window 标签：A 用 `window=ordinal` 是对的；但 `tauri` 目标一旦放行，`app::emit::to` span 会以 `format!("{target:?}")` 记下目标窗口标签（`tauri-2.11.5/src/manager/mod.rs:588-602`）。
  - 建议：导出时把所有 id 重映射为稠密序号，时间改为采集相对值，pid 改为固定小编号（Chrome JSON 只需区分进程），机型/系统/WebKit 版本等环境字段在保存框中逐项列出。
- **S3 · §5.5 `settings.json` · 次要**：设置文档含 `connections`、`mountedRoots` 与 tombstones（`docs/APPLICATION_SETTINGS.md:233-236`）；“非密的 Resource/Query 设置”须写成节白名单（`queryEngine`、`openBudget`、`evidence`、`workerJobs`）。L0 的“每类算子合计”只能取 `ExecutionPlan::name()`，不能取 `fmt_as` 文本。
- **S4 · §5.3、§5.5 段校验与配额 · 次要**：A 对 WebView/Worker 段做与 V1 同级的字段校验是对的；但 Worker 是较不可信的一侧，Host 合并环需要按来源分配额与速率上限，否则一个出错或被攻破的 Worker 可以挤掉 Host 与 WebView 的事件。
- **S5 · §5.6「新建 issue」· 次要**：应用目前没有打开 URL 的能力（无 opener 插件，`objc2-app-kit` 未启用 `NSWorkspace`），新增即扩依赖或权限；预填 URL 在用户确认前就把摘要送到 github.com 并留在浏览器历史，且受 URL 长度限制；`docs/agents/issue-tracker.md` 是 agent 用的 `gh` 约定，不是产品流程。只留“复制摘要”和“在 Finder 中显示”。
- **S6 · §10.3 与 SECURITY.md · 重要**：`SECURITY.md:688` 把 “privacy and telemetry policy” 列为 release 阻断项；release 采集入口要在该条下写清包里有什么、怎样用测试证明（B2 的哨兵测试），而不只是“遥测政策不变”。zip 需要新依赖（锁文件无 `zip`，`flate2`/`crc32fast` 只是传递依赖）或由 Host 调 `/usr/bin/ditto`；A §10.1 只列了 `tracing-subscriber`。

## 5. 性能与开销

“关闭态零成本”对 Rust 侧基本成立：`tracing` 已经在 Host 与 Worker 图里（经 `tonic`、`h2`、`hyper`、`tower`、`reqwest`），装上全局订阅器后这些 callsite 被激活但按 target 过滤为 never，只多一次缓存过的 interest 判断。不成立的是编进 `tauri/tracing` 的构建（F2 (c)(d)）和下列几处：

- **P1 · §5.5 缓冲上限对 §5.4 采样率 · 重要**：WebView 的 20,000 事件是一个共享环，`frame.interval` 每帧一个 `C` 事件；V1 实测 WKWebView 约 60 Hz（暖 Open Latest 约 1.69 s 内 100 次回调），约 5.6 分钟填满，10 分钟采集会把同一个环里的 Open/Query span 挤掉。“缓冲过半时”提交约 10,000 事件，按 A 自己的 200 B/事件估约 2 MB，正好压在 V1 快照命令 2 MiB 上限（`src-tauri/src/plugin_performance.rs:19,247`），超限整批拒收。建议帧间隔按秒聚合（分位与超阈计数，10 分钟只有 600 条），span、计数器、瞬时事件分配额，提交分块 ≤1 MiB 并尽量放在停止时。Host 50,000、Worker 20,000 在不开 `tauri` span 时足够。
- **P2 · §8「关闭态 ≤1 ms」· 重要**：V1 A/B 中两次关闭态生命周期 B1/B2 的点击→AX 中位数就相差 2 ms（1,417.5 与 1,419.5），V1 文档也自认两次生命周期隔离不出 11.5 ms 的因果成本。≤1 ms 低于该方法的噪声底。关闭态成本应由进程内微基准给出（每个禁用测点的 ns × 每次 Open/Query 的测点数），A/B 只作粗检。
- **P3 · §5.4 探针与交互延迟 · 重要**：
  - (a) 100 ms 心跳只在任务覆盖心跳到期时刻时可见：时长 L（50–100 ms）的任务被记为 >50 ms 的概率约 (L−50)/100，60 ms 的任务只有约 10%。`task.long.approx` 的计数严重低估，不只是“长度下界”，不宜作 HUD 计数。
  - (b) 页面隐藏或窗口被遮挡时 WebKit 节流定时器，迟到会被误判为长任务；A 只给 rAF 加了可见性门。
  - (c) `PerformanceObserver({entryTypes: [..., 'event']})` 不能同时设 `durationThreshold`（规范只在 `type` 形式生效），`entryTypes` 形式用默认 104 ms 阈值，16–104 ms 的交互全部看不到；须单独 `observe({type: 'event', durationThreshold: 16, buffered: true})`。
  - (d) Event Timing 的 `duration` 按 8 ms 粒度取整，由它推出的“呈现延迟”有 ±8 ms 误差。
- **P4 · §5.4 HUD 独立 React root · 次要**：独立 root 只把 Profiler 的 id 分开，不分开主线程；2 Hz 的提交与覆盖层重绘仍落在被测的帧里。数据通路问题见 C7。
- **P5 · §5.4、§5.5 dev 常开 · 重要**：原生验收都在 `bun run dev` 或隔离 debug app 上做（`docs/LOCAL_ACCEPTANCE.md:57`，#596 记录），P02 基线也是开发版。dev 常开 HUD、rAF 循环、100 ms 探针与 `<DiagProfiler>`（React 开发构建里 Profiler 子树逐 fiber 计时）会进入此后每一次验收与基线。需要一个全关开关，验收与基线记录写明其状态；dev 数字只用于定位（后续计划原则）。
- **P6 · §5.3 stderr 日志 · 重要**：订阅器默认 `off` 且没有 stderr 输出层，`eprintln!` 改成 `tracing` 后 Host 现有 stderr 日志会消失，而原生验收要看 Host 日志（后续计划第 1 阶段“Host 日志无错误”）。保留 `eprintln!` 或加始终开启的 stderr 层；日志门面不应是本方案的目标（F10）。
- **P7 · §5.4 User Timing 门面 · 次要**：`mark`/`measure` 条目进全局缓冲，规范上 `maxBufferSize` 为无穷，不清理就随采集与 dev 常开增长；按 mark 名配对时，并发的同名 span 会配错；A 自己也认定 Web Inspector 不显示 User Timing。门面直接用两次 `performance.now()` 写环更简单；`editorWindows.ts` 的 mark 常开、不受开关控制，并入命名空间前先给它设界。
- **P8 · §5.2 时钟对齐 · 次要**：经墙钟换算再用起止配对做“漂移”校正，会把 NTP 调整或系统睡眠误当漂移，把时间轴抹歪；固定的“±2 ms”也不是推出来的。采用 B 的四时间戳校准（多次往返取最小 RTT，报告实测不确定度）；若实测 Rust `Instant` 与 WebKit 单调时钟同属不计睡眠的 uptime 时基（未核实），配一次即可。验证时统计“接收早于发送”的因果违例数。
- **P9 · §5.3 订阅器装配 · 次要**：filter 的位置不清。V1 模式开、采集关时投影需要 span，`BoundedTraceLayer` 却不该写环，得用 per-layer filter；`cargo test` 一个进程里全局默认订阅器只能设一次，现有 V1 测试依赖 `OnceLock` 读环境变量（`plugin_performance.rs:26`），须写明测试策略。
- 缺的验证：控制消息预算下的段丢弃单测（B1）；多窗口（C2）；HUD、rAF 循环、100 ms 探针各自开/关的 A/B；10 分钟满速采集的丢弃计数；导出时的峰值内存（整包 JSON 在 Host 里拼，应流式写出）。

## 6. 测点完整性

### 6.1 打开文件

1. 冷启动分解：`worker.ensure` 应拆成 `posix_spawn`、`sandbox_init` 自限、TLS 根证书预载（ADR-0167 “TLS trust is loaded first”，远程能力插件）、Hello、两条 lane 连接；`--describe` 归应用启动（F5）。
2. 格式识别：Open 之前 Host 读文件头字节做 recognition（`WorkspaceFormatRecognition`，`src-tauri/src/format_plugin_runtime.rs`），未列。
3. 远程源：S3 的请求数、字节、等待与凭据等待（ADR-0169：凭据等待仍占执行单元），只在 §7 出现，没进测点表。
4. Open 之后的首个 Preview 与 Page detail 读取（ADR-0160）：V1 有 `dataPreview`/`metadataPreview`，A 的链路里没有。
5. 每个 Session 的 Worker 内存增量（P02：约 39.9 MiB/Session）与 WebView 持有读数（V1 `retained*`）；A 只有进程级 footprint。

### 6.2 Query

1. `query.parse` 与逻辑规划分不开：`sql_with_options` 一次完成解析、只读校验与逻辑规划（`crates/prisena-default-worker/src/query_engine.rs:367-374`）；要分须改用 `sql_to_statement`/`statement_to_plan`，并保住 ADR-0164 的诊断分类。
2. 逻辑优化跑两次：`into_optimized_plan()` 为 Plan 证据优化一次，`create_physical_plan()` 内部再 `optimize` 一次（`crates/prisena-query/src/lib.rs:251-262`；`datafusion-55.1.0/src/execution/session_state.rs:777-785`）。`plan.optimize` 与 `plan.physical` 互相重叠；Plan 证据渲染（`logical_artifact` 等）没有测点。
3. `metadata.table.build` 发生在 `TableProvider::scan` 里（`crates/prisena-plugin-sdk/src/adapter.rs:140-160`），也就是物理规划期间，不在规划与执行之间。
4. 上下文构造与注册表（`build_context_with_resources`、`register_table`）未列。
5. 排队原因：ADR-0169 有并发槽、执行单元、内存超额阻断、受保护队首的 bypass credit、cohort barrier（是拒绝不是等待）、凭据等待占单元，`job.queue.wait` 需要 `reason`。`peakReservation`“取自现有内存池账”不成立：现有 ledger 没有峰值，要新增记账。

### 6.3 UI 渲染

1. 窗口维度（C2）。
2. `frame.long` 的 50 ms 阈值对滚动太粗（60 Hz 下 33 ms 已掉一帧）；按 >16.7、>33、>50 ms 分桶。
3. 虚拟表格空白：滚动时视口内尚未渲染的行数（由 `scrollTop` 推出的可见范围对比已渲染范围）；`grid.scroll` 目前只是标签。
4. 交互回退口径：“`pointerdown` → rAF → `setTimeout`”测到下一帧之后的任务开始，不是呈现；与 Event Timing 的值不能混在一个分布里汇总。
5. React 提交：开发构建（StrictMode 双调用、开发版 React）里的 `react.commit` 只能定位，不能进摘要表的 p95；摘要表须注明构建档。

### 6.4 被当作可测、实际不可测或口径有误

`ipc.*`（在 `tauri=info` 下不存在，Channel 没有 span，F2）；HUD 的 WebContent footprint（C7）；从 `jsonDecode` 拆出的 `result.validate`（F4）；冷 Open 中的 `--describe`（F5）；独立的 `query.parse`、`metadata.table.build` 的位置、`plan.optimize`（§6.2）；“现有”的 `peakReservation`；Event Timing 三段的精度与阈值（P3）；`task.long.approx` 的计数（P3）；跨 realm 的固定 ±2 ms（P8）。

## 7. 争议轴立场

| 轴 | A 的选择 | 我的选择 | 理由 | 代价 |
| --- | --- | --- | --- | --- |
| 采集格式 | 一个 Chrome JSON | Chrome JSON 只作导出投影；证据以类型化记录为准（同 B）；不用 Perfetto proto | 文本、可 diff、Perfetto UI 能开；`prost` 本就在 Host 图里（`tonic-prost`），proto 的真实成本是引入 Perfetto 的 trace `.proto` 并再钉一个描述符摘要，且只有一个查看器 | 文件比 proto 大数倍，帧数据必须先聚合；包内两份数据共享预算 |
| Worker 段通道 | `JobSnapshot` 字段（备选 scratch 文件） | 独立继承 datagram FD（同 B），并双向使用：Host→Worker 发开始/停止与时钟 ping，Worker→Host 发记录 | B1 排除控制 lane；scratch 有 S1 的读取风险且要协议告知路径；datagram 与现有描述符 lane（fd 201，`UnixDatagram` 对）同构，非阻塞 try-send 天然“可丢弃”，Host 持续读，Worker 崩溃前发出的记录仍在；双向使用顺带解决 C3 | 改 Worker 的继承 FD 白名单（`crates/prisena-format-worker-runtime/src/native.rs:385`）与启动契约并写 ADR；生产 Worker 目前只在 fd 201 上收不发，受限进程里的发送须原生验证；本机 `net.local.dgram.maxdgram` 2,048 B、`recvspace` 4,096 B，记录须小于 1 KiB 或调大 socket 缓冲，丢弃要带序号计数 |
| release Help 菜单 | 进 | 进，但后置：只导出 data-free 包；前置门是 B2 的哨兵测试、SECURITY.md 隐私条目（S6）与 release 包验收 | 产品还没有 release；`SECURITY.md:688` 把隐私政策列为 release 阻断项 | 用户汇报通道晚于开发态能力上线 |
| release 可勾 L1 | 待定（倾向可勾） | 不提供（L2 也删）；SQL/计划只在本机显示，由用户自行复制 | B3；包对用户不透明且常附在公开 issue；Plans ▸ Raw 已可复制 | 开发者要人工把 SQL 与 span 对上，深挖需要最小复现 |
| dev 默认开 `tauri/tracing` | 第 4 阶段测后定 | 否；只做显式实验构建，永不用于验收与基线 | F2：改变 `eval` 语义、每次 invoke 多一次序列化、Raw 响应被 Debug 格式化、IPC span 是 TRACE 级而 A 的 filter 是 `info` | 没有 Tauri 内部的反序列化/响应分解，用 Prisena 命令入口与出口的测点和 WebView 侧 invoke 计时代替，更深的看 Instruments |
| 自写有界 Layer vs `tracing-chrome` | 自写 Layer + `tracing-subscriber` | 首选不引入 `tracing-subscriber`：在 V1 闭合枚举上扩出带起点的记录（同 B 的 typed facade）。若所有者要 `tracing`，则同意自写 Layer、不用 `tracing-chrome`（它经无界 channel 流式写出，没有环与字段白名单），只用 `registry` 与 `filter::Targets`，关默认特性 | C1：闭合性由类型保证、零新依赖、无全局订阅器；导出包里第三方 span 本就被过滤 | 插件 adapter 要经 SDK 钩子上报阶段（`docs/PLUGINS.md` adapter 契约要改），`tracing` 则不用；没有 `#[instrument]` 的便利，接 tokio-console、Tracy 要另行引入 |
| HUD 形态 | WebView 内独立 React root，2 Hz | Status Bar 一行（Job 结束时更新，帧卡顿计数按秒更新）+ 按需打开的阶段表（B 的最近 20 个 attempt）；不做常驻 2 Hz 覆盖层 | P4、C7：不在被测 WebView 里持续渲染；按需打开的表本身就是显式动作，可排除在测量窗口外 | 滚动时没有实时帧计，要看就开 Web Inspector Timelines |
| 阶段顺序 | Rust 核心先，再 Worker、WebView、Developer 层 | 不选“Rust 基础设施先”，也不让导出等所有者决策：第 1 阶段给 Open 链路的 Worker 分段加几个定长数值字段（`WorkerJobTiming`，几十字节，放得进 B1 中 2,387 B 的余量，仍走 V1 stderr）+ dev Status Bar + 每秒帧直方图；第 2 阶段交付 B 的“已有阶段录制导出”（data-free、目录包）；独立通道与深层测点放最后 | 当前最大未知是暖 Open 1,562 ms 的 `workerExecute`，约占 WebView 终态读数 1,686 ms 的 93%，V1 已有阶段回答不了；导出是安全边界，应等 §0 的决定 | 定长字段与之后的记录机制并存一段时间；要更新 G1 夹具与描述符摘要；导出比 B 晚一个阶段 |
| dev 常驻监测 | dev 常开 | dev 默认开，但有一个全关开关，验收与基线写明开关状态 | P5 | 多一个开关和一个记录字段 |
| 时钟对齐 | 墙钟起止配对加漂移校正，标 ±2 ms | B 的四时间戳校准，报告实测不确定度，不导出日历时间 | P8、S2 | 依赖往返采样；同一时基的假设须先实测 |
| 录制时长与容量 | 10 分钟；20k/50k/20k 事件 | 5 分钟上限，事件数与字节双限（同对比草稿的折中）；帧数据按秒聚合后时长不再是主要成本 | P1；B 的 120 秒对含长 Query 与取消的复现偏紧 | 长场景只能得到 partial |

## 8. 未核实

- WKWebView（不只是 Safari）在 26.2 起是否默认开启 Event Timing；以运行时 `supportedEntryTypes` 为准。
- Rust `Instant` 与 WebKit 单调时钟是否同属不计睡眠的 uptime 时基（P8 的前提）。
- Seatbelt profile 下 Worker 在继承的 datagram socket 上发送是否放行（受限 Worker 已能写继承的 Unix stream lane，同类但未实测）。
- Safari Web Inspector 是否仍不显示 User Timing（A 引的是 2018 年的论坛答复）。
- Firefox Profiler 对自定义 `X`、`C` 与 flow 事件的导入程度；“第二个查看器”应在第一次真实导出时验证。
- `tauri-plugin-devtools` 的版本、日期与 CrabNebula 的行为（与本文结论无关）。
