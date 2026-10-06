# 可观测性方案 B 的对立面审查

审查对象：[方案 B](observability-design-b-20261005.md)（有界录制器与离线诊断报告）。对照：[方案 A](observability-design-20261005.md)。
日期 2026-10-06，文件名沿用两份方案的日期。基线 `main` `fe53be59`（#596）。只读核对仓库文件与命令输出，不运行 app，不做 native 验收；本文不是实现记录。
严重度：**阻断**＝按原文实施会破坏仓库底线或已记录契约；**重要**＝影响证据正确性、成本或关键可用性，实施前应改；**次要**＝措辞、引用或局部改进。

## 0. 总评与需所有者先决定的事

**一句话总评**：B 守边界的方式比 A 更贴合仓库底线，可以作为骨架：只有一个 data-free 级别，导出前重映射身份，不新增依赖，诊断与 Job channel 隔离。
但它在 Worker 通道和时钟校准上设计过度，有几处“已有阶段”的映射是错的，还漏掉了最便宜的 `WorkerJobTiming` 定长字段，以及跨 owner 争用、凭据等待、Document 浏览等测点。应按本文收窄后再实施。

- **阻断**：没有发现。B 的前提都成立：FD 白名单、Seatbelt、owner/child 目录、ADR 规则、V1 词汇都核对过；默认关闭、有界、无数据、不改 Job 结果、不新增 Tauri 权限、无遥测这几条底线，B 的设计都守住了。
- **重要**（12 项）：
  - 4 KiB 的包与 macOS 2 KiB 的 datagram 上限冲突（1.2）。
  - WebView 一侧的校准没有落点，native 与 Editor realm 的校准是多余的（1.6）。
  - `resultBridge` 与 `statePublish` 的映射错误（1.7、1.8）。
  - V1 的开关在启动时就固定了，B1 的工作量被低估（1.9）。
  - 漏掉了定长计时字段这条路（2.2）。
  - “不 fence”与现行安全姿态不一致却没有点明（2.3）。
  - 应把重映射的必要性写进文（3.2）。
  - bucket 的保护被精确耗时削弱（3.3）。
  - idle CPU 预算可能与持续运行的 rAF 矛盾（4.2）。
  - 速率与导出容量互不推导（4.4）。
  - 长 Query 与偶发卡顿交付不了（4.6）。
  - 此外，§5 的三条链路共列出 13 个重要遗漏。
- **认同 B 而不认同 A 的地方**：
  - Worker 段放不进 JobSnapshot：余量只有约 2.4 KiB。
  - L1/L2 违反“无数据”。
  - 原样导出的 attempt ID 带有日历时间。
  - Editor 呈现的 Run 需要在实际呈现它的 document 里布探针。

**需所有者优先决定的三件事**
1. 普通（release）构建是否提供手动录制与导出，以及是否允许从 Watching“保存最近 30 秒”。这属于产品范围，决定 ADR ① 的范围和整个 UX。
2. 导出包里的计数精度：结构与传输计数保持精确（与 V1 一致），还是全部做 shape bucket。这是隐私与诊断价值之间的取舍。
3. Worker 深层数据投入多少：先只做 `WorkerJobTiming` 定长终态字段，还是现在就投资独立的诊断 FD，并同时接受“畸形诊断不 fence”这一安全姿态。

## 1. 事实核对

B 的 17 个相对链接全部存在。逐条核对 B 引用或依赖的仓库事实：

| # | B 位置 | 核对结论 | 证据 | 建议（严重度） |
| --- | --- | --- | --- | --- |
| 1.1 | §3.1 新 FD 须改参数解析、白名单与 close-on-exec | **成立**。B 未写的两个前提：Worker 要求环境变量为空、cwd 为 `/`，stdout/stderr 被接到 `/dev/null`；所以 Worker 侧的启停只能走通道消息，B 的 `Begin/Stop` 正是这一结论 | `native.rs`：`parse_descriptors` 只接受 10 个参数，另有 `validate_process_envelope` 与 `reject_unexpected_inherited_fds`；`supervision.rs` 的 `spawn_worker`：`POSIX_SPAWN_CLOEXEC_DEFAULT`、子 FD 198–201、空 envp | 补记这两个前提（次要） |
| 1.2 | §3.1“每包最多 4 KiB” | **与 macOS 默认值冲突** | 本机 macOS 27.0.1 的 `sysctl`：`net.local.dgram.maxdgram: 2048`、`recvspace: 4096`。按 XNU 行为，超过发送缓冲的 datagram 返回 `EMSGSIZE`（仓库内未实测）。现有 descriptor lane 已为同类问题把 `SO_RCVBUF` 提到 256 KiB（`descriptor_lane.rs`） | 写明两端的 `SO_SNDBUF`/`SO_RCVBUF`，或把包压到 ≤2 KiB，并加单测（**重要**） |
| 1.3 | §3.1 Seatbelt 下的双向继承 socket 须 native 验证 | **成立且必要**。descriptor lane 只有 Host→Worker 一个方向（Worker 只 `recvmsg`），profile 内由 Worker 发 datagram 尚无先例；不过 gRPC 两条 lane 是同一 profile 下双向工作的继承 stream，风险低 | `sandbox.rs`（`deny default` + `system.sb`）；`descriptor_lane.rs` | 保留（认同） |
| 1.4 | §3.2 Editor 经 owner bridge 提交，Host 校验 owner/child 目录 | **基本成立，但 Host 认证不了来源**。WebKit 把 popup 的每个 `invoke` 都当作 opener 的调用；owner 与 child 同源、共用一个 WebContent 进程，bridge 是同步 JS 调用 | `editor_windows.rs` 的模块注释与 `owner_label`；`editorWindows.ts` 的 `parentEditorWindowHost` 以及 “share one WebContent process” 注释；`EditorWindowDirectory` | 把“校验”写成“presentation 编号必须属于发起调用的 owner”；来源认证既无必要也做不到（次要） |
| 1.5 | §3.2 探针注入实际呈现 document 的 rAF 与 visibility | **成立，并指出了 V1 的一个真实缺口**（推断，未做 native 验证）：`pluginRenderPerformance` 是模块单例，而 child 挂载自己的 React realm；Run 在 Editor 中呈现时，owner 里布下的探针大概率按超时或隐藏过期 | `RunAccountPages.tsx` 在 layout effect 里调用 `committed(runId)`；`editorWindows.ts` 写明 “Children mount their own UI realm” | 认同 |
| 1.6 | §3.3 “用诊断通道做四时间戳校准” | **WebView 一侧没有落点**：WebView 只有 `invoke` 和 Host `emit` 的事件，没有 datagram 通道。另一方面，Host 与各 Worker 可以直接读系统级的 `mach_absolute_time`/`CLOCK_UPTIME_RAW`，跨进程同源，不需要校准（平台事实，仓库内未实测）；Editor realm 与 owner 同进程、同 agent，同步读一次双方的 `performance.now()` 即得偏移 | `editorWindows.ts` 同进程注释；Tauri IPC 只有 invoke/emit | 只为“owner WebView↔Host”做校准：由 WebView 发起 `invoke`，Host 回传自己的单调时间，区间公式不变；native 与 Editor realm 改用共享时钟（**重要**：过度设计且未落地） |
| 1.7 | §5.2 “外层 envelope parse/ajv、header parse/ajv”算作已有 `resultBridge` 的总段 | **映射错误**。`resultBridge` 在 `fetch_format_job_result` 的 invoke 返回时就结束了；外层 `splitFramedResponse`（`JSON.parse`）与 `validateWire(validateFormatJobResultEnvelope)` 不在任何 V1 阶段内；tabular header 的 parse/ajv、`tableFromIPC`、一致性检查与 `freezeWire` 都在 `pluginDecode` 内 | `formatOperation.ts` 的 `fetchFramedResult`（先记 `resultBridge`，后调 `framed`）与 `claimFetched`；`tabularPayload.ts` 的 `decodeQueryRunPayload` | 把 envelope 段标为“V1 未覆盖”；header/Arrow 细分挂在 `pluginDecode` 下（**重要**：证据标签） |
| 1.8 | §5.1 “Document validator/一致性检查/冻结”算作已有 `statePublish` 的总段 | **映射错误**。`decodeOpenResult` 在 `pluginDecode` 内运行；`statePublish` 只测 reducer `dispatch` | `nativeInspectorApi.ts` 的 `claimFormatJobResult(…, decodeOpenResult)`；`useWorkspaceSources.ts` 的 `publishOpened` | 同上（**重要**） |
| 1.9 | §8 B1 “已有链路可录制”，由原生菜单启停 | **范围被低估**。V1 的三处开关都在启动时固定：Host `plugin_performance::enabled()` 是 `OnceLock`，每条 Worker 连接在建立时决定 `wire_enabled`，WebView 在 bootstrap 时只读一次 `plugin_performance_mode`。Worker 终态计时与开关无关，总会上报 | `plugin_performance.rs`；`operation.rs`（`ConnectorCounts.wire_enabled`）；`pluginPerformanceNative.ts`；`job.rs`（`worker_timing`） | B1 要先把这三处改成运行时开关；开关打开之前就已建立的连接，lane 字节记为 unavailable（**重要**） |
| 1.10 | §6.1 菜单与文案进入 typed i18n catalog | **不准确**。原生菜单文案在 `native_shell_copy.rs`，该文件注明 AppKit 菜单读不到 TS catalog | `src-tauri/src/native_shell_copy.rs` | 原生菜单文案放 `native_shell_copy.rs`，WebView 文案放 `src/i18n/`（次要） |
| 1.11 | §8 B0 单独作为“契约与测试底座” PR | **不合仓库惯例**。近期 ADR 都随首个实现 PR 落地：0164 #557、0165 #579、0167 #581、0168 #582、0169 #596 | `git log -- docs/decisions/016*` | 把 B0 并入 B1，ADR 与首个生产者/消费者一同提交（次要） |
| 1.12 | §7 Off/Watch/Record 各 30 次、随机交替 | **测法未落到仓库惯例**。后续计划的原则：不新增 CI 或 integration target，真实进程测量写成默认 ignored 的测试，经探针脚本运行，结果写入带日期的研究记录 | `plugin-platform-followup-plan-20261004.md`“原则” | 写明探针阶段（spawned Worker 部分沿用 `HostedPlugin::spawn`），WebView 部分沿用 P02 的 native AX 法（次要） |

## 2. 架构与契约

- **2.1 与 ADR-0165 的关系（认同）**：descriptor lane 携带源 authority（每个 datagram 一张 ticket、一个 right），且只有 Host→Worker 一个方向。B 拒绝复用它是对的；接收端拒绝 `TRUNC/CTRUNC`、关闭多余 right，也与 `descriptor_lane.rs` 的做法一致。
  新的情况是 Host 第一次要接收 Worker 发来的 ancillary data，ADR 应写明 Host 的 `recvmsg` 只保留足以发现并关闭这些 right 的控制缓冲。
- **2.2 JobSnapshot 确实装不下 Worker 深层段，但 B 漏掉了最便宜的路（重要，§3.1/§8 B3）**。
  - 证据：`RESULT_SNAPSHOT_RESERVE_BYTES` 为 4 KiB（`grpc.rs`）。最宽结果快照在 envelope 以外占 1,709 B，余量约 2.4 KiB（后续计划第 1 阶段实测）。`the_widest_result_snapshot_fits_one_control_message` 逐字段解构 `WorkerJobTiming`，新增字段必须先放进最宽夹具。
  - 这支持 B 否定 A 的 ≤16 KiB `TraceSegment`。但同一组事实也说明：给 `WorkerJobTiming` 加几个定长 `optional uint64`（planning、execute、encode，以及 capture 的 read/parse/build）只多几十字节，现有测试就能证明装得下。
  - B §8 说“不改 protobuf，所以不触发描述符生成”，把成本说重了。加法式 proto 修改在本仓库是常规流程：P02 的 `worker_timing`、ADR-0164、0168、0169 都走过；`build.rs` 用 protoc 33.4 校验 `EXPECTED_DESCRIPTOR_SHA256`，Host 与 Worker 本来就按同一 build identity 一起重建。
  - 独立 FD 要改 spawn、参数、白名单与缓冲，加一个 Host 接收线程和私有分帧与版本，还要做 Seatbelt native 验证，并更新 ADR 与 SECURITY.md。
  - 建议把 B3 拆开：B3a 用定长终态字段，覆盖“`workerExecute` 是 1.5 s 黑盒”的主要诉求；B3b 的流式通道等证据表明确实需要 partial 或进行中的时间线时再做。
- **2.3 “畸形诊断不 fence”偏离现行安全姿态，B 没有点明（重要，§3.1）**。
  - SECURITY.md 现行写法是 “Invalid marked projection envelopes or Job diagnostics fence the actual connection”（ADR-0164）。B 对新通道的处理是：畸形包丢弃并计数，超限关闭诊断端点，不 fence。
  - 这有道理：如果 fence，诊断就能改变 Job 结果，违反底线。但按 `docs/agents/domain.md` 的要求，这类与现存约束的冲突必须显式提出。
  - 建议在 ADR 中裁决并同步 SECURITY.md：schema 无效与超速同样处理，关闭本 epoch 的诊断端点，记录固定码，不重试，不影响 Job。
- **2.4 ADR 的范围（次要，§8）**。按 domain.md，门面 API 本身不需要 ADR；需要 ADR 的是新的跨进程通道（进程边界加 wire 契约）、native 导出 authority，以及“普通构建提供用户录制”这一产品范围。
  - B 的 ADR ① 覆盖前两项；第三项只列为所有者问题，应并入 ①。
  - ADR ② 未必成立：`react-dom/profiling` 是已锁定的 `react-dom` 包的一个入口，不是新依赖，按规则写进 BUILD.md 与 CHANGELOG 即可。
  - 另外，BUILD.md 里的 “build selection” 指插件选择（`build-configs/*.json`），Vite 的 profiling 模式不是 build selection。
- **2.5 不引入 `tracing` 的代价：大体估对（次要，§4）**。
  - 事实：`tracing` 0.1.44 在锁文件中，只被 h2、hyper-util、object_store、tonic、tower 使用（`cargo tree -i tracing`）；`tracing-subscriber` 不在锁文件中；Tauri 的 `tracing` feature 未开。所以 A 需要新增依赖并钉版本，B 不需要。
  - B 的隐私顾虑有具体对象（object_store 在远程读取时的事件字段，未逐字段核实），但 Layer 上同时做 target 与字段白名单就能集中兑现，这一条 B 说重了。
  - B 说轻了的有两点：跨 `.await` 的上下文（DataFusion 执行、Job runtime）要手工传递或用 task-local；Tauri IPC 与 h2 流控等待没有任何消费者，始终是盲区。
  - 结论：面向约 40 个闭合测点，typed facade 是更好的默认。开发态的 `tracing` 桥接留作有证据时再议的选项，届时另写 ADR。
- **2.6 V1 的终态没有写（次要，§4）**：B 让 V1 stderr 与新 recorder 互斥，但没说 V1 最后怎么办，而研究脚本依赖 `PRISENA_TRACE_PLUGIN_PERF` 的 stderr 行。建议 B4 二选一：退役 V1 stderr，或把它定为由同一 recorder 供数的自动化接口。

## 3. 安全与隐私

- **3.1 诊断 FD 的 DoS 面：策略基本够，执行位置没写（次要，§3.1 与 §9）**。
  - B 已有每包上限、速率与字节预算、超限关闭、只 try-send。
  - 缺的有三处：
    - Off 时 Host 应当完全不读这个 socket，让内核队列（recvspace）兜住内存。
    - 接收者应当是专用的阻塞线程。`WorkerConnection` 自带 2 线程的 Tokio runtime（`operation.rs`），诊断任务放在那里会与 Job channel 争用。
    - 收到任何 `SCM_RIGHTS` 都应直接关闭端点，而不是逐个关闭后继续读；控制缓冲只留发现它们所需的大小。
- **3.2 身份重映射是必需的，B 是对的，但应把证据写进文（重要，§3.2）**。V1 的 attempt ID 带有日历时间：`createOpenRequestId()` 生成 `open-${Date.now().toString(36)}-…`（`browserFixtures.ts`），保留计数的 attempt ID 是 `retention.${Date.now()…}`（`pluginRetention.ts`）。
  原样导出就会泄露毫秒级的操作时刻，与 B“不导出日历时间”的承诺冲突；A 的 `args` 白名单含 `attemptId`，同样会泄露。
  建议：在离开 Host 内存之前完成重映射，本地预览也只用重映射后的编号；sentinel 测试要断言导出字节中不出现任何原始 ID。
- **3.3 “严格 data-free + shape bucket”不是无泄露，而且两头吃亏（重要，§5 与 §6.3）**。
  - B 保留精确耗时。对近似线性的阶段（Arrow IPC 编码、capture 读取、fetch），用耗时除以同一份 manifest 里机器的吞吐，往往能比二进制量级的 bucket 更准地估出字节量（估算）。所以 bucket 给的保护比看上去弱，却实打实降低了诊断价值。
  - V1 已在导出精确的 `bytes`（`PluginPerformanceRecord.bytes`），P02 的研究 CSV 也公开了精确字节数。
  - 建议分两类：结构与传输计数（文件字节、Row Group、列、Page、帧字节、batch）按 V1 保持精确；只对随数据取值变化的基数（结果行数、过滤后行数、保留行数）做 bucket。这项由所有者决定。
  - attempt 顺序与相对时间会暴露工作流（做了哪些动作、停顿多久），但不暴露内容；只要预览写明即可接受。
- **3.4 重映射后开发者仍能定位，但要靠用户可见的编号（次要，§3.2 与 §6.2）**。稠密编号保留了报告内 attempt→Job→epoch 的关联，但用户说不出“哪一个 Run 慢”。
  建议录制条与预览在本地 Open/Query 条目旁显示同一编号（如“Query #3 · 1.8 s”），用户可在 issue 里引用 #3；Tab 标题与 Run ID 一律不导出。

## 4. 开销与可行性

| # | B §7 / §6 的预算 | 判断 | 依据与建议 | 严重度 |
| --- | --- | --- | --- | --- |
| 4.1 | Off 零成本 | 可验证 | 用单测间谍断言关闭时不读时钟，再用 V1 的同二进制 A1/B1/B2/A2 法复核（V1 在关闭时确实产生 0 条记录）。“固定成本”需补两项：每个 Worker 常驻的第 5 个 FD；lane 计数器改为运行时开关后（见 1.9），每次 poll 多一次 relaxed 原子读 | 次要 |
| 4.2 | Watching：墙钟 ≤2%，可见 idle CPU ≤1 个百分点 | 墙钟目标合理；CPU 目标可能与 B 自己的设计矛盾 | Watching 在可见 idle 窗口持续跑 rAF，主线程以 60/120 Hz 被唤醒，开销未核实。B 也没定义分母（单核还是整机）。建议只在交互、Job、滚动窗口和短暂的刷新率估计窗口内跑 rAF，CPU 按单核等价值计。注意 `ri_user_time` 是 Mach 时间单位，第 5 阶段在 Apple M2 Max 上实测为 41.67 ns/单位（`host_policy_probes.rs`），不能当作纳秒 | 重要 |
| 4.3 | Recording：中位数 ≤5%，p95 ≤10%；UI handler 摊销 ≤0.2 ms | 热路径可验证，冷路径不现实；per-frame 上限过松 | V1 的热 Query 分布很窄（同二进制 A/B 中应用 Query 时长的中位数为 164 ms，p95 为 167–169 ms，每档 n=40），5% 的差值测得出来。冷 Open 每个样本都要新进程（V1 只有 n=1），每档 30 次 native 冷启动不现实：Worker 侧改用 `HostedPlugin::spawn` 探针，native 冷样本按小样本注明。5% 比 V1 观测到的约 0.8% 宽，但对更深的探针是现实的，报告须写明观测扰动。0.2 ms 适合离散动作；每个 rAF 回调应按 ≥10,000 帧摊销测量，并远低于 0.05 ms（估算目标） | 次要 |
| 4.4 | 32 MiB、全局 2,000 records/s、`records.ndjson` ≤8 MiB | 三个数互不推导 | 2,000 × 120 s = 240,000 条；按每条约 140–150 B 估算，8 MiB 只装得下约 55,000 条。最高速率下导出的只是约四分之一，而内存里却能存约两个包的量。建议由导出容量反推速率（120 s 时约 500 条/s），或明确写成“高速率下导出按优先级取子集” | 重要 |
| 4.5 | WebView 每秒 ≤1 个 batch、≤256 条/64 KiB | 可行 | 远低于 V1 `submit_plugin_performance_snapshot` 的 2 MiB 上限；Worker 的 4 KiB 包见 1.2 | — |
| 4.6 | 默认 30 s、上限 120 s | 足够覆盖已测场景，覆盖不了长 Query 和偶发卡顿 | 已测的冷 Open 发起到终态 2.2–2.4 s，热 Query 约 0.2 s，取消 drain 的 p95 为 1.6–1.8 s，第 5 阶段的长连接 0.57 s，30 s 都覆盖得住。缺口有三：超过 120 s 的 Query 在终态前拿不到任何 Worker 计时；偶发卡顿无法按需复现；冷 Worker 只有在首个 Open 之前开录才录得到（Worker 懒启动），应用启动本身不在范围内。建议加两个显式动作：一是“录到本次录制里开始的 Open/Query 结束为止”（≤10 min）；二是从 Watching“保存最近 30 秒”，同样经预览，不算静默纳入 | 重要 |
| 4.7 | 目录四文件，用户手动压缩 | 汇报这一步摩擦最大 | GitHub issue 不能上传目录，`.ndjson` 是否为允许的附件类型未核实；要贴进 issue 正文的摘要还得打开目录去找。不新增依赖的替代做法：导出单个 `.json`，用 Chrome JSON 对象格式，`traceEvents` 放投影，另加一个 `prisena` 键放 manifest/report/records（Perfetto 是否忽略未知顶层键未核实），再配“复制摘要”按钮。`zip` 不在锁文件中；`flate2`/`crc32fast` 只是传递依赖，直接使用仍是依赖决策 | 次要 |

另外，B 没有说清 Watching 与 HUD 是否进入普通构建：§1 说的是“开发者”，§6.1 却放在 Help 菜单里。HUD 应挂在独立的 React root 上，以免扰动 `<Profiler>` 的数据（次要）。

## 5. 测点完整性

B 的三张表与 V1 对得上的部分没有问题：`frameGapMax`、各种 feedback 与 cancel 阶段、`nativeDispatch`、`workerExecute/Finalize`，以及 Editor 的 User Timing（ADR-0125）。下面只列遗漏或定义含糊的测点，严重度都是**重要**，除非另行注明。

**打开文件（§5.1）**
1. 远程 Open 的凭据与金库解锁等待：包括 JobEventHub 的凭据应答（后续计划第 3 阶段）和原生 vault sheet 上的人工等待。应与 picker 一样单列，排除在自动链路统计之外。
2. Open 之后的 Document 浏览：retainedProjection（零 I/O 的 `project_retained_format_evidence`）与 liveRead（Page detail，ADR-0160；data Preview），各自 invoke→decode→commit→帧机会。V1 已有 `DataPreview`/`MetadataPreview`，而 B 的表里没有 Preview。
3. 外层 framed envelope 的 parse 与 ajv：V1 未覆盖（见 1.7），Open 的 Document 结果同样经过这一步。
4. Open 的取消：control、drain 与反馈帧。V1 文档仍把它列为 P02 未做项，B 只列了 Query 的取消。
5. Worker 丢失→重启→Retry 的时延（epoch 变化）：B 只说“结束对应轨道”（次要）。

**Query（§5.2）**
1. 排队原因：同 owner 还是其他 owner 占着槽（#595 的 Window 轮转，唯一 slot 不抢占）；ADR-0169 共享预留的等待与拒绝；cohort barrier 期间新 Query 被暂拒。B 只有一个含糊的 capacity enum，而录制范围限于单个 owner，其他 owner 的占用会被藏起来。需要匿名的“其他 owner 占用”次数与时长，不带身份。
2. 内存：ADR-0169 账户的峰值，以及 spill 的次数与字节（#596 已实测过 Sort spill）。
3. 结果保留截断：产出的行与 batch 对比实际保留的。V1 资源基线里就有“retaining 500 result rows and 64 of 96 Arrow batches”这样的情形。
4. 远程 Query 的凭据等待，与打开文件第 1 条相同。
5. SQL 编辑器的输入响应：B 明确不采键盘。可以只记聚合的“按键→commit”延迟直方图，不记键值，也不记逐键时刻（次要）。

**UI（§5.3）**
1. 主线程调度延迟：setTimeout 心跳的实际延迟是主线程阻塞时长的下界，B 没有纳入（理由见下段）。
2. 输入排队：B 说 handler 计时“测不到主线程开始处理之前的排队”。如果 WebKit 的 `event.timeStamp` 与 `performance.now()` 同基（未核实，可在运行时检测），用 `event.timeStamp`→handler 开始就能测到。
3. 解释帧间隔的瞬时事件：resize 与 live-resize、focus/blur、窗口遮挡。B 只把后台与 sleep 排除出统计，没有记录这些事件，读报告的人无法解释 gap。
4. WebContent 内存的逻辑代理：V1 已有 `retained*` 阶段（Session、Tab、Run 对象、payload 对象、编码字节、live lease；见 `pluginRetention.ts`）。B 只写了 `webContentMemory=unavailable`，没有用上它们。
5. 环境：芯片、核数、内存、显示刷新率、热状态、低电量模式、电源。manifest 只有 OS、app 与 build，而 B §5.3 自己就要求 60 Hz 与 120 Hz 分开统计。

**哪些 unavailable 过于保守**
- *事件循环延迟*：过于保守。命名为“主线程延迟下界”并说明含义，就不会被误读成 Long Task。只在窗口可见且聚焦时计数，阈值取 ≥50 ms 以高于计时器合并的噪声。代价是 10 Hz 的空回调。
- *交互延迟*：部分过于保守。Event Timing 随 Safari 26.2 的 WebKit 提供（应用最低支持 macOS 26.0），B 按特性检测处理，这是对的。回退路径用 `event.timeStamp` 到 handler 开始、再到反馈帧机会，比 A 的“rAF + setTimeout 到下一帧”更准；只对已注册的 action 记录，并做聚合。
- *WebContent 内存*：物理归属在普通构建中维持 unavailable 是对的。没有公开的 PID API，私有 SPI 不能进普通构建，P02 的进程清单法只适合开发脚本。但应把 V1 的逻辑保留计数作为标注清楚的代理纳入。

## 6. 争议轴立场

| 轴 | B 的选择 | A 的选择 | 我的选择 | 理由 | 代价 |
| --- | --- | --- | --- | --- | --- |
| 门面 | typed facade；User Timing 只作可选镜像 | `tracing` + 自写 Layer；前端 User Timing | **B**；开发态 `tracing` 桥接留作日后选项 | 约 40 个闭合测点从生产端就闭合；不新增依赖（`tracing-subscriber` 不在锁文件中） | 跨 `.await` 要手工传上下文；Tauri IPC 与 h2 仍是盲区 |
| 数据模型 | canonical `records.ndjson` + Chrome JSON 投影 | 单一 Chrome JSON | **采用 B 的模型，但以单文件交付**：一个 `.json` 里同时放 `traceEvents` 与 `prisena`（manifest、report、records） | partial、误差、测点定义与“未投影”记录都需要有地方放，不能让查看器决定证据的含义；单文件省掉压缩这一步 | 要写投影代码，包内有重复；Perfetto 是否忽略未知顶层键需核实 |
| Worker 深层上报 | 独立的继承 datagram FD | 控制 lane 上 JobSnapshot 的 ≤16 KiB 段；scratch 文件为备选 | **分两步**：先给 `WorkerJobTiming` 加定长终态字段；有证据需要进行中的时间线时再上 B 的 FD。否决 JobSnapshot 段与 scratch | 快照余量约 2.4 KiB，装不下 16 KiB 的段，装几个 u64 绰绰有余，且有逐字段测试兜底（见 2.2）。scratch 要让 Host 读 Worker 可写的目录（symlink 与 TOCTOU 风险），Host 也不知道目录路径 | Job 到终态之前看不到 Worker 内部；要按常规流程重新生成 proto 描述符 |
| 时钟对齐 | 所有 realm 都做四时间戳校准 | 开始与结束各配对一次墙钟，标 ±2 ms | **只校准 owner WebView↔Host**，由 WebView 发起 invoke；native 进程用系统级单调时钟；Editor realm 与 owner 同步互读 | Mach 时钟在各进程间同源；Editor 与 owner 同进程、同 agent（见 1.6） | 依赖平台事实，需要一条 native 测试 |
| 脱敏 | 只有 data-free 一级；公开包只给 shape bucket | L0/L1/L2；L1/L2 可含文件名、SQL、计划、路径 | **单一 data-free 级别**；结构与传输计数精确，随数据取值变化的基数做 bucket | L1/L2 违反已定的“无数据”底线；精确耗时已经透露量级，全部 bucket 的保护有限（见 3.3）；V1 已在导出精确的 `bytes` | 已知数据集的形状指纹会稍容易识别 |
| 录制时长与容量 | 默认 30 s，上限 120 s；32 MiB；包 ≤16 MiB | 10 min；20k/50k/20k 事件环；ZIP 含设置与日志 | **采用 B 的默认值，加两个显式扩展**：录到 Job 结束（≤10 min）；从 Watching 保存最近 30 s。速率由导出容量反推（见 4.4） | 包小，便于审阅；长 Query 和偶发卡顿也能交付 | 状态机多两条分支 |
| 近似指标是否进包 | 不进，标 unavailable | 进：长任务近似、交互近似、WebContent footprint 近似 | **进，但命名为下界或代理**：主线程延迟下界、基于 `event.timeStamp` 的输入延迟、V1 逻辑保留计数；物理 WebContent 归属只进开发包 | 成本低，且如实命名后不会冒充正式指标；API 缺失时这是唯一线索 | 有被误读的风险，report 必须给出定义 |
| 阶段顺序 | B0 契约 → B1 录制并导出已有阶段 → B2 UI → B3 FD → B4 包 | ADR → Rust 核心 → Worker → WebView 与采集会话 → 开发层 → 工具 | **采用 B 的顺序并收窄**：B0 并入 B1；B1 不含 HUD，只做 Host recorder、运行时开关（见 1.9）和导出；B3a（定长字段）提到 UI 之前；FD 等有证据再做 | 尽早形成可用闭环，ADR 随首个实现落地（仓库惯例）；定长字段是打开 Worker 黑盒最便宜的办法 | collector 后期要迁移；早期报告深度有限 |
| 预填 issue 的 URL | 不打开带诊断数据的 URL；由用户自己建 issue | 打开预填标题与摘要的 URL 或 `gh` | **URL 里不带任何数据**：至多一个只含模板名的静态 URL，摘要经“复制到剪贴板”交给用户 | URL 的查询串在页面加载时就发给了 GitHub，早于用户点击提交；应用现在没有打开外部 URL 的路径（只有 `tauri-plugin-dialog`，没有 opener） | 用户要多粘贴一次 |
| 畸形诊断的处理 | 丢弃并计数，超限关闭诊断端点，不 fence | 校验失败只丢该段并计数 | **不 fence，但写进 ADR 与 SECURITY.md**；畸形与超速一样，关闭本 epoch 的诊断端点 | 诊断不能改变 Job 结果 | 违反协议的 Worker 仍继续服务 Job，与 ADR-0164 的 fence 姿态不同（见 2.3） |

## 7. 核对证据索引

- Worker 启动与限制：`crates/prisena-format-worker-runtime/src/native.rs`（参数、环境、FD 白名单、CLOEXEC）、`sandbox.rs`、`descriptor_lane.rs`（单向、`SO_RCVBUF` 256 KiB）；`crates/prisena-format-plugin-host/src/supervision.rs`（`spawn_worker`）。
- 控制消息预算：`crates/prisena-format-plugin-contract/src/grpc.rs`（`CONTROL_ENCODED_MESSAGE_BYTES`、`RESULT_SNAPSHOT_RESERVE_BYTES`）、`proto/format_worker.proto`（`WorkerJobTiming`）、`build.rs`（描述符 SHA 与 protoc 33.4）；`crates/prisena-format-worker-runtime/src/job.rs` 的 `the_widest_result_snapshot_fits_one_control_message`；1,709 B 来自[后续计划](plugin-platform-followup-plan-20261004.md)第 1 阶段。
- V1 开关：`src-tauri/src/plugin_performance.rs`（`OnceLock`）、`crates/prisena-format-plugin-host/src/operation.rs`（`CountedIo`、`wire_enabled`）、`src/api/pluginPerformanceNative.ts`；阶段词汇：`crates/prisena-core/src/host_api.rs` 的 `PluginPerformanceStage`。
- 前端解码链：`src/api/formatOperation.ts`（`fetchFramedResult`、`framed`、`claimFetched`）、`src/api/tabularPayload.ts`、`src/api/wire.ts`（生成的 ajv 8 validators）、`src/api/nativeInspectorApi.ts`、`src/workbench/useWorkspaceSources.ts`。
- 身份与保留：`src/api/browserFixtures.ts`（`createOpenRequestId`）、`src/workbench/pluginRetention.ts`。
- Editor Window：`src/editorWindows.ts`、`src-tauri/src/editor_windows.rs`（opener 路由、`EditorWindowDirectory`、`owner_label`）、`src-tauri/capabilities/*.json`、`src-tauri/src/native_shell_copy.rs`。
- 安全与 ADR：`SECURITY.md`（诊断 fence、无遥测）；ADR-0164/0165/0167/0168/0169；`docs/agents/domain.md`；`git log -- docs/decisions/016*`。
- 命令：`cargo tree --locked --offline -i tracing`；`grep` 锁文件（`tracing-subscriber`、`zip` 不在其中，`flate2`、`crc32fast` 只作为传递依赖存在）；`sysctl net.local.dgram.maxdgram net.local.dgram.recvspace`（macOS 27.0.1）。
- 未核实、需原型或 native 验证：Seatbelt 下由 Worker 发送 datagram；`EMSGSIZE` 的具体阈值行为；`event.timeStamp` 的时间基；Perfetto 是否忽略未知顶层键；GitHub 允许的附件类型；持续运行 rAF 的 idle CPU 开销。
