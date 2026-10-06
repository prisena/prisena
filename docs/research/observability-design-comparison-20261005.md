# 可观测性设计对比：方案 A 与方案 B，2026-10-05

状态：定稿，2026-10-06。designer 对 A 的审查与 reviewer-2 对 B 的审查都已回填（§3、§5、§7），§6 是综合后的建议。
四份文件：[A](observability-design-20261005.md)（Lead）、[B](observability-design-b-20261005.md)（developer 独立撰写，初稿完成后才读 A，其 §11 列了分歧）、[A 的审查](observability-design-review-20261005.md)（designer）、[B 的审查](observability-design-b-review-20261005.md)（reviewer-2）。
A 与 B 保持被审查时的原文，没有改写；A 的事实更正记录在 §3.3。四份都只是设计，未改代码、依赖或默认值，也不是原生验收记录。仓库事实取自 `fe53be59`。

## 1. 一句话

- **A**：以 Rust `tracing` 与前端 User Timing 为统一门面，三个进程的 span 合并成一条 Chrome Trace Event JSON 时间线；Capture（所有构建）与 Developer（debug 构建）两层；L0/L1/L2 三级脱敏；最长 10 分钟录制；导出 zip（trace、摘要、环境、设置、日志）。
- **B**：产品专用的 typed recorder，canonical `records.ndjson` 加 Chrome JSON 投影；Worker 深层测点走一条新的独立继承 datagram FD；公开包只有严格 data-free 一级（身份重映射、数据形状分桶）；默认 30 秒、最长 120 秒录制；导出四文件目录，用户自行压缩。

## 2. 共识（不需要所有者决定）

默认关闭；有界；诊断失败不改变 Job 结果；Host 经 `NSSavePanel` 导出，WebView 不提供路径；离线查看器（Perfetto UI）；跨 WebView 类型由 Rust 定义并 `wire:write` 生成；Query 内部指标仍取自精确执行计划，不重建计划；production React 不回调 `<Profiler>`，标 unavailable；无上传、无 release SLA；V1 记录与基线保留。审查后新增的共识：导出包严格 data-free（见 §3.1 B3）、时钟用四时间戳校准、不导出日历时间与真实 PID。

## 3. A 的审查结果（Lead 已核实关键证据）

### 3.1 三项阻断

| 编号 | 问题 | Lead 核实 | 后果 |
| --- | --- | --- | --- |
| B1 | A §5.3 让 Worker 的 `TraceSegment`（≤16 KiB）搭 `JobSnapshot` 经控制 lane 上报；终态快照本身带至多 60 KiB 的结果 envelope | `CONTROL_ENCODED_MESSAGE_BYTES = 64 KiB`、`RESULT_SNAPSHOT_RESERVE_BYTES = 4 KiB`（`crates/prisena-format-plugin-contract/src/grpc.rs:6,13`）；最宽结果快照实测 63,149 B，只剩 2,387 B | 超限会以 ResourceExhausted 结束通道、连接失败，违反“诊断不改 Job 结果”。控制 lane 作为深层上报通道**不可行**；Job 终态之后与进程级的 span 也没有载体 |
| B2 | A §5.5 默认 L0 包含 `log.txt`（最近 2,000 条由 `eprintln!` 迁来的事件） | Host 每次启动打印 `described format Worker <可执行文件绝对路径> (build …)`（`description.rs:281-285` → `format_plugin_runtime.rs:122`），开发构建路径含 `/Users/<name>`；失败消息是任意文本 | 默认包会带出用户名与任意错误文本，与 ADR-0164 冲突。包内不能有自由文本日志，只能收闭合词汇事件，并加导出包哨兵扫描测试 |
| B3 | A §4.3 的 L1（文件名、SQL、计划文本）与 L2（完整路径）与 A §0.1 自述的底线冲突 | 计划文本含 SQL 字面量（即值）；V1 Record contract 明确拒收 | 与 B §11 的判断一致。导出包只保留严格 data-free；SQL/计划只在本机显示，由用户自行复制（Plans ▸ Raw 已可复制） |

### 3.2 改变结论的重要发现

- **`tauri/tracing` 不是纯观测开关（F2）**：Tauri 2.11.5 的 IPC span 全是 TRACE 级，A 的 `tauri=info` 过滤会把它们全部滤掉；放行后字段就是完整请求体与响应（含 SQL、路径，Raw 结果被 Debug 格式化）；`span.record` 的参数在关闭态也求值；`tauri-runtime-wry` 在该 feature 下把 `eval_script` 改为同步等主线程，而 Channel 推送就是 `eval`，会阻塞 tokio 线程；`ipc/channel.rs` 没有 span。对比草稿此前称它“低风险可选”不成立。**结论：只做显式实验构建，永不用于验收与基线。**
- **引入 `tracing-subscriber` 的前提不成立（C1）**：A 否定“扩展 V1 记录”的理由是扁平记录无法表达嵌套，但 Chrome `X` 事件本身就是扁平记录，嵌套由同一 tid 上的时间包含推出；V1 的闭合枚举已在 Rust 定义并生成。零依赖的“V1 扩起点”应先评估。
- **`format-host:check` 门禁（F1）**：脚本只拒绝 engine crate 与白名单外的 `prisena*` 包，不看第三方依赖；新 crate `prisena-diagnostics` 会被判违规，要么改白名单（承载 ADR-0144/0155 的规则），要么放进 `prisena-format-plugin-contract`。
- **V1 投影不完整（F3）**：`PluginPerformanceStage` 共 43 个阶段，A §6 只对应约 21 个（`retained*` 11 个、lane 累计 4 个、`frameGapMax` 等未对应）；它们多是计数或瞬时值，“span 关闭时投影”产生不了。
- **多窗口 realm（C2）**：`main`、`prisena-window-*`、`prisena-editor-*` 各有自己的 `performance.timeOrigin`、缓冲与帧循环；A 继承了 V1 没有窗口字段的盲点。段、时钟配对、HUD 都要按窗口，事件带窗口序号，不导出窗口标签。
- **协议改动被低估（C3）**：向 Worker 发“采集开始/停止”与时钟配对、Worker 懒启动与 Retry 新 epoch 的“采集中”状态、Host 向各窗口发“开始/冲刷”，都是 proto 或 Tauri 事件契约。
- **HUD 缺数据通路（C7）**：HUD 要显示 Host dispatch、Worker execute 与三进程 footprint，需要一条 Host→WebView 推送契约；能力目录明确“no paths or process ids”，A 又说 WebContent pid 不进产品代码，HUD 却要显示 WebContent footprint，自相矛盾。
- **缓冲与提交（P1）**：WebView 20,000 事件共享一个环，每帧一个 `C` 事件约 5.6 分钟填满；“过半提交”约 2 MB 正好压在 V1 快照命令 2 MiB 上限。帧间隔应按秒聚合（10 分钟只有 600 条）。
- **探针口径（P3）**：100 ms 心跳对时长 L 的任务命中率约 (L−50)/100，严重低估；`PerformanceObserver({entryTypes})` 形式下 `durationThreshold` 无效（默认 104 ms），须单独 `observe({type: 'event', durationThreshold: 16})`；Event Timing 的 `duration` 为 8 ms 粒度。
- **关闭态 ≤1 ms 低于噪声底（P2）**：V1 两次关闭态生命周期本身相差 2 ms；关闭态成本应由进程内微基准给出。
- **dev 常开进入验收（P5）**、**stderr 日志会消失（P6）**：需要全关开关；保留 `eprintln!` 或始终开启的 stderr 层；日志门面不应是本方案目标。
- **泄露路径（S2）**：V1 retention 的 `attemptId` 内嵌 `Date.now()`；真实 PID；`tauri` span 记录窗口标签。导出时 id 重映射为稠密序号、时间改为采集相对值、pid 改固定小编号。
- **scratch 备选（S1）**：被攻破的 Worker 可在 scratch 放符号链接指向 Host 可读文件；选它必须 `O_NOFOLLOW` + `fstat` 校验并经 Hello 告知路径。
- **zip 与“新建 issue”（S5、S6）**：锁文件无 `zip` crate，要么调 `/usr/bin/ditto`；应用没有打开 URL 的能力，预填 URL 在确认前就把摘要送到 github.com，只留“复制摘要”与“在 Finder 中显示”；`SECURITY.md:688` 把隐私政策列为 release 阻断项，release 采集入口须在该条下写清包内容与测试证明。
- **PR 惯例（F12）**：本仓库 ADR 随实现同一 PR 落地，正文不可变；A 第 3 阶段同时含新命令、菜单、导出与 V1 迁移，须拆成“WebView 仪表（无新命令）”与“采集会话与导出（安全边界）”；新建 `docs/DIAGNOSTICS.md` 会与 `docs/PLUGINS.md` 的诊断一节重复所有权。

### 3.3 A 的事实更正（A 原文未改）

| 位置 | 更正 |
| --- | --- |
| §5.4、§6.1 #17 | `jsonDecode` 只有 `TextDecoder` + `JSON.parse`；生成校验器在 `pluginDecode` 里，“大文档校验耗时完全不可见”不成立，该拆的是 `pluginDecode`（校验 / 模型构造） |
| §6.1 #4 | `--describe` 在应用启动时执行一次，不在冷 Open 路径 |
| §2.1 | WebView 单例日志容量 1,024（2,048 是类上限）；Open、Preview 与每个渲染探针结束都会 flush，不只 Query 后 |
| §2.2、§3.6 | “没有进程资源采样”已过时：#594 的 `host_policy_probes.rs` 已用 `proc_pid_rusage(RUSAGE_INFO_V4)` 读 footprint/峰值/线程数，并实测 CPU 时间单位是 Mach 绝对时间而非纳秒 |
| §2.2 | ADR-0168 的探针已测得 adapter 返回到 WebView `completed` 中位 0.87 ms，“无法回答 Worker 完成到终态之间去了哪里”言过其实 |
| §3.3 | `reload` 是模块不是 feature；`env-filter` 会带入 `matchers`/`regex-automata`/`thread_local`；只需 `prisena=trace|off` 时用 `filter::Targets` 并关默认特性 |
| §0.6 | `tauri.bundle.conf.json` 写的最低系统是 11.0；回退以运行时 `supportedEntryTypes` 为准，不断言“最低 26.0” |
| §6.2 | `query.parse` 与逻辑规划分不开（`sql_with_options` 一次完成）；逻辑优化跑两次（Plan 证据一次、`create_physical_plan` 内再一次）；`metadata.table.build` 发生在 `TableProvider::scan` 即物理规划期间；`peakReservation` 目前没有记账，要新增 |
| §5.5 | `PRISENA_TRACE_PLUGIN_PERF=capture` 会同时打开 V1 stderr 模式（Host 只看变量是否存在），应用独立变量 |

## 4. 分歧矩阵（含审查立场）

| 轴 | A | B | designer（审 A） | reviewer-2（审 B） | Lead 综合 |
| --- | --- | --- | --- | --- | --- |
| 仪表化门面 | Rust `tracing` + 自写有界 Layer；前端 User Timing | 窄 typed facade，字段在类型上闭合；User Timing 仅可选镜像 | 首选不引入 `tracing-subscriber`，在 V1 闭合枚举上扩出带起点的记录；若要 `tracing`，自写 Layer + `Targets`，不用 `tracing-chrome` | 选 B 的 typed facade；开发态 `tracing` 桥接日后另议 | 采 B：零新依赖、闭合由类型保证；代价是插件 adapter 经 SDK 钩子上报阶段（`docs/PLUGINS.md` adapter 契约要改），跨 `.await` 的上下文要手工传 |
| 数据模型 | 单一 Chrome JSON | canonical records + Chrome JSON 投影 | 同 B | B 的 canonical + 投影，但以单个 `.json` 交付 | 采 B 的模型，单文件交付（`traceEvents` + `prisena` 键） |
| Worker 深层上报 | 控制 lane `JobSnapshot` 字段（备选 scratch 文件） | 独立继承 `SOCK_DGRAM` socketpair，非阻塞 try-send | 独立 datagram FD，且双向使用（兼做开始/停止与时钟 ping）；控制 lane 不可行（B1），scratch 有符号链接风险（S1） | 先做 `WorkerJobTiming` 定长字段，有证据再上 FD；否决 JobSnapshot 段与 scratch | 两位审查者一致：先加定长终态字段（放得进约 2.4 KiB 余量，常规 proto 流程）；独立 FD 作为第 4 阶段的证据驱动项，包 ≤ 2 KiB、专用阻塞接收线程、Off 时不读、收到任何 `SCM_RIGHTS` 即关闭端点；Seatbelt 下发送须原生验证 |
| 脱敏 | L0/L1/L2 | 仅 data-free，分桶，不 hash | 包严格 data-free，L2 删除；SQL 只在本机显示 | 单一 data-free；结构与传输计数精确，数据基数 bucket | 单一 data-free；计数精度由所有者定（建议结构/传输计数精确） |
| 录制时长与容量 | 10 分钟；20k/50k/20k 事件环 | 30 秒默认、120 秒上限；slot 与字节双限 | 5 分钟上限，事件数与字节双限；帧数据按秒聚合 | B 的 30/120 秒，加“录到 Job 结束（≤ 10 分钟）”与 Watching“保存最近 30 秒”；速率由导出容量反推 | 默认 60 秒；可延长到本次录制内开始的 Job 结束（≤ 10 分钟）；Watching 可保存最近 30 秒；slot 与字节双限，帧按秒聚合 |
| 包内容 | zip：trace、摘要、环境、设置、日志 | 目录四文件；无日志、无设置 | 不含自由文本日志（B2）；设置只按节白名单（`queryEngine`、`openBudget`、`evidence`、`workerJobs`）；zip 要么新依赖要么 `ditto` | 单个 `.json`；不新增 `zip` 依赖 | 单个 `.json`（投影 + manifest/report/records），设置快照按节白名单，无自由文本日志；不压缩 |
| 近似指标 | 事件循环延迟近似长任务；捕获阶段近似交互延迟 | 无 API 即 unavailable | 100 ms 心跳严重低估，不宜作计数；交互回退口径与 Event Timing 不能混成一个分布 | 进包，但命名为下界或代理 | 进包，命名为“主线程延迟下界”“输入延迟（timeStamp→handler）”“逻辑保留计数”；report 给出定义；HUD 不把下界样本当长任务计数 |
| WebContent 内存 | 产品不猜 pid；开发脚本近似 | unavailable | HUD 不能显示 WebContent footprint（C7） | 物理归属 unavailable；用 V1 `retained*` 作逻辑代理 | unavailable + 逻辑保留计数代理；开发脚本另行 |
| 框架 span | dev 加 `tauri/tracing` | 不开 | 否；只做显式实验构建 | 日后另议 | 只做显式实验构建，不用于验收与基线 |
| HUD | WebView 内独立 React root，2 Hz | 1 Hz HUD + 最近 20 个 attempt 的阶段表 | Status Bar 一行 + 按需打开的阶段表；不做常驻覆盖层 | 独立 React root；B1 不含 HUD | Status Bar 一行 + 按需阶段表，挂独立 root；需要 Host→WebView 的闭合推送事件 |
| 汇报 | 复制摘要；预填 issue URL | 不建 issue、不开 URL；复制模板 | 只留“复制摘要”与“在 Finder 中显示” | URL 不带任何数据，至多一个静态模板 URL；摘要走复制 | 只留“复制摘要”与“在 Finder 中显示”；不打开带数据的 URL |
| 阶段顺序 | ADR → Rust 核心 → Worker → WebView → Developer → 工具 | 契约 → 已有阶段录制导出 → UI/桥 → Worker FD → 稳定包 | 第 1 阶段先给 Open 链路的 Worker 分段加定长数值字段（放得进 2,387 B 余量，仍走 V1 stderr）+ dev Status Bar + 每秒帧直方图；第 2 阶段才是 B 的录制导出；通道最后 | 采 B 的顺序并收窄：B0 并入 B1，定长字段提前，FD 等证据 | 见 §6：定长字段与 dev 状态栏先行；录制导出为第二阶段的安全边界 PR；FD 第四阶段 |
| 时钟 | 墙钟起止配对，固定 ±2 ms | 四时间戳校准，报告不确定度 | 同 B；验证“接收早于发送”的违例数 | 只校准 owner WebView↔Host（经 `invoke`）；native 共享系统时钟；Editor 与 owner 同步互读 | 采 reviewer-2 的简化；验证“接收早于发送”的违例数 |
| 多窗口 | 未处理 | 按 presentation realm（≤ 8 个）汇聚 | 必须按窗口（C2） | 认同 B；Editor 中呈现的 Run 要在实际呈现它的 document 里布探针 | 按 presentation realm 汇聚，事件带窗口序号 |
| 日志 | `eprintln!` 迁 `tracing`，有界日志进包 | 不扩常规日志 | 保留 stderr；日志门面不是目标 | 未单独评价 | 保留 stderr；日志门面不是目标 |

## 5. B 的审查结果（reviewer-2，Lead 已核实关键证据）

没有阻断级发现：B 依赖的仓库事实（FD 白名单与 close-on-exec、Seatbelt、owner/child 目录、ADR 规则、V1 词汇）都成立，六条底线都守住了。重要问题 12 项，另有 13 个测点遗漏。

| 编号 | 问题 | Lead 核实 | 后果 |
| --- | --- | --- | --- |
| 1.2 | B §3.1 每包 4 KiB 与 macOS 默认 datagram 上限冲突 | `sysctl net.local.dgram.maxdgram` = 2,048、`recvspace` = 4,096；现有描述符 lane 已把 `SO_RCVBUF` 提到 256 KiB（`descriptor_lane.rs:41-46`） | 包须 ≤ 2 KiB 或两端显式设 `SO_SNDBUF`/`SO_RCVBUF`，并加单测 |
| 1.6 | 四时间戳校准在 WebView 一侧没有落点；native 与 Editor realm 的校准多余 | WebView 只有 `invoke`/事件；Host 与 Worker 可直接读系统级单调时钟；Editor 与 owner 同进程 | 只校准 owner WebView↔Host，由 WebView 发 `invoke`；其余共享时钟 |
| 1.7/1.8 | 两处“已有阶段”映射错误：外层 envelope 的 parse/ajv 不在任何 V1 阶段里；tabular header/Arrow 解码与 Document 校验都在 `pluginDecode` 内 | 与 designer 对 A 的 F4 一致 | envelope 段标“V1 未覆盖”，细分挂在 `pluginDecode` 下 |
| 1.9 | B1 工作量被低估：V1 三处开关都在启动时固定 | Host `OnceLock`；每条连接的 `wire_enabled`（`operation.rs:251`）；WebView bootstrap 只读一次 | 从菜单启停必须先改成运行时开关 |
| 2.2 | B 漏掉最便宜的路：给 `WorkerJobTiming` 加定长 `optional uint64` 字段 | 现有 message 只有三个字段（`format_worker.proto:345-349`）；快照余量约 2.4 KiB；最宽夹具逐字段测试兜底；加法式 proto 改动在本仓库是常规流程 | 先做定长终态字段，独立 FD 等证据需要进行中时间线时再做；同一事实也否定 A 的 16 KiB 段 |
| 2.3 | “畸形诊断不 fence”偏离 SECURITY.md 与 ADR-0164 的 fence 姿态，B 未点明 | SECURITY.md 现行写法是畸形 Job diagnostics fence 连接 | 在 ADR 中裁决并同步 SECURITY.md：畸形与超速同样关闭本 epoch 的诊断端点，不 fence、不重试 |
| 3.2 | 身份重映射是必需的 | `createOpenRequestId()` 与 retention 的 attempt ID 都内嵌 `Date.now()`（`browserFixtures.ts:92`、`pluginRetention.ts:115`） | 在离开 Host 内存前完成重映射；哨兵测试断言导出字节中不出现原始 ID |
| 3.3 | 全部 shape bucket 的保护被精确耗时削弱，又损失诊断价值 | V1 已导出精确 `bytes`，P02 的研究 CSV 也公开了精确字节 | 结构与传输计数保持精确，只对随数据取值变化的基数做 bucket；由所有者决定 |
| 4.2 | Watching 的 idle CPU ≤ 1pp 可能与持续 rAF 矛盾 | — | 只在交互、Job、滚动与短暂刷新率估计窗口内跑 rAF；`ri_user_time` 是 Mach 时间单位，不是纳秒 |
| 4.4 | 2,000 records/s × 120 s 与 8 MiB 互不推导 | 按每条约 140–150 B，8 MiB 只装约 55,000 条 | 由导出容量反推速率（约 500 条/s），或写明高速率下按优先级取子集 |
| 4.6 | 30/120 秒覆盖已测场景，但长 Query 与偶发卡顿交付不了 | 已测冷 Open 2.2–2.4 s、热 Query 0.2 s、取消 drain p95 1.6–1.8 s | 加两个显式动作：录到本次录制内开始的 Job 结束（≤ 10 分钟）；从 Watching“保存最近 30 秒”，都经预览 |
| 4.7 | 目录四文件、手动压缩的摩擦最大 | `zip` 不在锁文件 | 导出单个 `.json`：`traceEvents` 放投影，另加 `prisena` 键放 manifest/report/records（Trace Event 格式把未识别的顶层键当作元数据）；配“复制摘要” |

13 个测点遗漏（打开文件 5、Query 5、UI 5，节选）：凭据/金库等待；Open 后的 Document 浏览与 Preview（V1 已有 `dataPreview`/`metadataPreview`）；Open 取消；Worker 丢失→Retry 时延；排队原因（其他 owner 占槽、ADR-0169 预留与 cohort barrier）；内存峰值与 spill；结果保留截断；主线程延迟下界；基于 `event.timeStamp` 的输入排队；resize/focus/遮挡瞬时事件；V1 `retained*` 作为 WebContent 内存代理；芯片、核数、刷新率、热状态与电源。

reviewer-2 认为 B 过于保守的三项：事件循环延迟（命名为“主线程延迟下界”即可进包）、交互延迟回退（`event.timeStamp`→handler 开始→反馈帧，比 A 的 rAF + setTimeout 更准）、WebContent 内存（物理归属维持 unavailable，但应纳入 V1 的逻辑保留计数）。

## 6. Lead 的综合建议（两份审查后定稿）

两位审查者在门面、数据模型、Worker 通道、脱敏、身份重映射、ADR 落地方式上结论一致。综合方案：用 B 的隐私与契约框架装 A 的测点覆盖，先用最便宜的改动打开 Worker 黑盒，再做录制导出，独立通道最后。

| 阶段 | 内容 | 不含 | ADR |
| --- | --- | --- | --- |
| 1 · 定长字段与开发态状态栏 | `WorkerJobTiming` 加 Open（footer 读取、元数据解码、结构捕获、Document 构造）与 Query（规划、执行、编码；排队等待及原因；内存峰值与 spill 若记账可得）的 `optional uint64` 字段，放进最宽快照夹具并重生成描述符摘要；dev Status Bar 一行（Job 结束时更新）与每秒帧直方图（按窗口）；全关开关；仍走 V1 stderr | 新通道、新命令、HUD 覆盖层 | 否（加法式 proto 改动是常规流程） |
| 2 · 录制与导出（安全边界） | V1 闭合枚举扩出带起点、窗口序号的类型化记录；V1 三处开关改为运行时开关；录制状态机（默认 60 秒；可延长到本次录制内开始的 Job 结束，≤ 10 分钟；Watching 保存最近 30 秒；都经预览）；WebView 段用生成的类型化请求提交；Host 合并，按来源配额与速率；离开 Host 内存前完成身份重映射，时间相对化，无 PID/窗口标签/日历时间/自由文本日志；`NSSavePanel` 导出单个 `.json`；“复制摘要”；哨兵扫描测试；`SECURITY.md` 隐私条目与“畸形诊断关闭端点、不 fence”的裁决；release 是否露出入口按所有者决定 | 深层 Worker 流式数据 | ADR ①（跨 realm 采集契约、导出 authority、产品范围），随本阶段 PR 落地 |
| 3 · WebView 仪表（无新命令） | 外层 envelope parse/ajv（V1 未覆盖）；拆 `pluginDecode`（校验 / 模型构造）；tabular header 与 Arrow 解码；网格首次可见与滚动手势汇总；Event Timing（`type` 形式、阈值 16 ms）与 `event.timeStamp`→handler 回退；主线程延迟下界（10 Hz 心跳，仅可见且聚焦）；resize/focus/遮挡瞬时事件；Editor Window 投影提交；V1 `retained*` 作内存代理；环境字段（芯片、核数、内存、刷新率、热状态、电源）；profiling 构建下的 `<Profiler>` 五区域（`react-dom/profiling` 不是新依赖，写 BUILD.md 与 CHANGELOG） | — | 否 |
| 4 · 独立诊断通道（证据驱动） | 双向继承 datagram FD：包 ≤ 2 KiB、显式 `SO_SNDBUF`/`SO_RCVBUF`、序号与丢弃计数、限速、专用阻塞接收线程、Off 时不读、收到任何 `SCM_RIGHTS` 即关闭端点；Worker 进行中阶段与 partial；冷启动分解（posix_spawn、sandbox_init、Hello、lane 连接）；owner WebView↔Host 经 `invoke` 的四时间戳校准 | — | ADR ②（进程边界 + 私有 wire 契约），随本阶段 PR 落地；先做 Seatbelt 下发送的原生验证 |
| 5 · 分析与基线 | `scripts/perf/` 摘要与对照脚本（输出与现有研究记录同形的 n/中位数/p95 表）；关闭态用进程内微基准，热 Query 用 V1 的同二进制 A/B，冷 Open 用 `HostedPlugin::spawn` 探针；V1 stderr 的终态（退役或由同一 recorder 供数）；owning docs 同步（不新建与 PLUGINS.md 重复的文档） | — | 否 |
| 可选实验 | `tauri/tracing` 实验构建；Instruments signpost；`samply` 对 Seatbelt Worker 的可行性 | 永不用于验收与基线 | 否 |

所有者应优先决定：
1. 普通构建是否提供录制与导出，以及是否允许从 Watching“保存最近 30 秒”（产品范围，决定 ADR ① 的范围）。
2. 导出计数的精度：结构与传输计数精确、只对数据基数做 bucket（建议），还是全部 bucket。
3. Worker 深层数据：先做定长字段（两位审查者都建议）还是现在就投资独立 FD，并同时接受“畸形诊断不 fence”的安全姿态。
4. 门面：扩展 V1 类型化记录（建议，零新依赖）还是引入 `tracing-subscriber`。
5. 录制上限（建议默认 60 秒、Job 结束延长 ≤ 10 分钟）与近似指标是否进包（建议进包、命名为下界/代理）。

## 7. 审查回填

### 7.1 designer 对 A（2026-10-06）

总评：方向可取、底线意识对，但按原文实施会在三处越过底线（B1–B3），`tauri/tracing` 与依赖决策的前提不成立，架构需要大改。详见 [审查全文](observability-design-review-20261005.md)；§3 为其摘要与 Lead 核实。未核实项（WKWebView 26.2 是否默认开 Event Timing、`Instant` 与 WebKit 单调钟时基、Seatbelt 下 datagram 发送、Web Inspector 现状、Firefox Profiler 对自定义事件的导入）留待实现阶段验证。

### 7.2 reviewer-2 对 B（2026-10-06）

总评：B 守边界的方式比 A 更贴合仓库底线，可以作为骨架；但在 Worker 通道与时钟校准上设计过度，几处“已有阶段”映射有误，漏掉了定长字段与若干关键测点，应收窄后再实施。详见 [审查全文](observability-design-b-review-20261005.md)；§5 为其摘要与 Lead 核实。未核实项（Seatbelt 下 Worker 发 datagram、`EMSGSIZE` 阈值、`event.timeStamp` 时基、Perfetto 对未知顶层键的处理、GitHub 附件类型、持续 rAF 的 idle CPU）留待实现阶段验证。

### 7.3 执行通道

方案 B 由 Orca Worker `developer`（Codex）撰写；A 的审查由 Orca Worker `designer`（Claude）完成；B 的审查由 Orca Worker `reviewer-2`（Claude）完成；两次审查都曾因 Worker 异常终止而重派一次。方案 A 与本文由 Lead 撰写。五份文件都未提交。
