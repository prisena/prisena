# 可观测性设计：UI 渲染、Query 与打开文件的性能检测，2026-10-05

本文是一份设计与调研记录，不是已实现行为的描述，也不是原生验收记录。它回答两个问题：
客户端（桌面应用）领域有哪些成熟的性能可观测性做法；Prisena 应该在现有
[V1 插件性能诊断](plugin-performance-diagnostics-v1.md)之上建成一套什么样的完整系统，
让开发时能持续看到性能信息，也能手动开启采集、导出并汇报给开发者。
基线：`fe53be59`（#596）。所有代码引用取自该提交。

## 0. 结论

1. **保留 V1 的三条底线**（默认关闭、有界、无数据：不含源路径、SQL、值、原始错误），把它从“一组按阶段计时的记录”升级为“三个 realm 共用的一条时间线”。
2. **统一仪表化门面**：Rust 侧用 `tracing` 的 span/event（Host 与 Worker 同一套，`tracing` 0.1.44 已在锁文件中作为传递依赖，但当前零使用）；WebView 侧用 User Timing（`performance.mark/measure`，`editorWindows.ts` 已按 ADR-0125 这样做），外加 React `<Profiler>`（仅开发/profiling 构建）。
3. **一种采集格式**：Chrome Trace Event JSON（`traceEvents`），三个 realm 的 span 合并成一个文件，用 `pid/tid` 区分进程与线程，用 flow 事件按 Job/attempt 把 WebView→Host→Worker 串起来。在 [Perfetto UI](https://ui.perfetto.dev)、[Firefox Profiler](https://profiler.firefox.com) 或 `chrome://tracing` 中离线打开，不依赖任何服务端。
4. **两个层级**：
   - *Capture*（所有构建都编译，默认关闭）：菜单或环境变量开启的手动采集会话，有界环形缓冲，停止后经原生保存面板导出一个 zip（trace、摘要、环境、设置、日志），默认脱敏；这是“手动打开采集信息，汇报给开发”的通道。
   - *Developer*（仅 debug 构建）：常驻 HUD（帧间隔、近似长任务、交互延迟、最近一次 Open/Query 各段耗时、三个进程的 footprint）、Tauri IPC span、React 提交耗时、进程资源采样、一键打开 Web Inspector。
5. **三条重点链路各有一张测点表**（§6）：打开文件 18 个测点、Query 17 个测点、UI 渲染 9 类信号；每个测点写明 realm、现状（已有/新增）、属性与禁止携带的内容。
6. **WKWebView 的硬约束决定了前端能测什么**（§3.4）：`performance.now()` 分辨率 1 ms；没有 `longtask`、`long-animation-frame`、`layout-shift`；Event Timing（交互延迟）自 Safari 26.2 的 WebKit 起可用，而应用最低系统是 macOS 26.0，因此必须按 `PerformanceObserver.supportedEntryTypes` 探测并提供回退。
7. 不采用托管式方案（OpenTelemetry collector、Sentry、CrabNebula 托管 UI）作为系统本身；安全策略仍是“无遥测”（[SECURITY.md](../../SECURITY.md)），导出只经用户手动操作。
8. 实施分 6 个 PR 大小的阶段（§9），第一阶段需要一份 ADR（依赖引入 + 跨进程采集契约）。本文不改任何代码、依赖或默认值。

## 1. 目标、范围与不做的事

| 目标 | 具体含义 |
| --- | --- |
| 开发时持续看到性能 | 不用外部工具也能知道“这次打开花了多久、卡在哪一段、有没有掉帧” |
| 手动采集并汇报 | 用户/测试者在正常构建中开启采集，复现问题，停止后得到一个可以附在 GitHub issue 里的包 |
| 覆盖三条链路 | 打开文件（Open）、Query、UI 渲染（含表格滚动、交互响应、React 提交） |
| 三个进程一条时间线 | WebView（WebContent）、Host（Tauri）、Worker（每插件一个进程）的 span 能对齐查看 |
| 可比较 | 同一 fixture、同一机器的两次采集能自动出中位数/p95 对照表，沿用现有研究记录的表格形式 |

不做的事：

- 不上传任何数据；不引入 collector、后端或账号。
- 不承诺 release 性能 SLA（[PRODUCT_MAP.md](../PRODUCT_MAP.md) 的 deferred 项不变）。
- 不改变 Job、Session、Run 的任何契约；诊断失败不能改变任何 Job 结果（V1 的既有规则）。
- 不新增 Tauri 权限，不让 WebView 提供文件路径（V1 的既有规则）。
- 不替换 DataFusion 已有的算子指标：Run 的 Plans ▸ Profile 仍是 Query 内部指标的权威来源，采集只引用它。

## 2. 现状盘点

### 2.1 已有的 V1 诊断（2026-09-24，P02）

| 组成 | 位置 | 要点 |
| --- | --- | --- |
| WebView 记录日志 | `src/api/pluginPerformance.ts` | `PluginPerformanceLog`：至多 2,048 条、冻结字段、关闭即清空；只接受生成的闭合词汇（realm/operation/stage/outcome）与安全标识符 |
| 帧采样 | `src/api/pluginFramePerformance.ts` | 仅在一个 Job 运行期间跑 `requestAnimationFrame`，产出该 Job 的最大帧间隔与回调数；探测 `longtask` 支持（WKWebView 为否） |
| 渲染探针 | `src/api/pluginRenderPerformance.ts` | 在 reducer 发布前布好探针，由真实内容的 layout effect 记 commit，再两次 rAF 记 first frame opportunity；至多 8 个挂起、10 s 过期 |
| 原生上报 | `src/api/pluginPerformanceNative.ts` | bootstrap 时读一次 `plugin_performance_mode`；Query 结束后把快照经 `submit_plugin_performance_snapshot` 发给 Host |
| Host 侧 | `src-tauri/src/plugin_performance.rs` | 进程启动时读 `PRISENA_TRACE_PLUGIN_PERF`；校验后以 `prisena-plugin-performance ` 前缀把 JSON 行写到继承的 stderr；2,048 行上限与 `truncated` 标记 |
| Host 测点 | `src-tauri/src/host.rs`、`job_events.rs` | `nativeDispatch`、`nativeWatch`、`nativeFetch`、`nativeCancel`；终态时记录 Worker 自报的 `workerExecute`/`workerFinalize` 与控制/批量两条 lane 的累计字节 |
| Worker 测点 | `crates/prisena-format-worker-runtime/src/job.rs` | `adapter.execute` 的 `Instant` 计时与 finalization 计时随 `JobSnapshot.worker_timing` 上报 |
| 词汇 | `crates/prisena-core/src/host_api.rs` | `PluginPerformanceRecord`/`Stage` 等在 Rust 定义并生成到 `src/generated/wire/` |
| 证据 | `docs/research/parquet-plugin-p02-20260924/` | 冷/热 Open、Preview、Query、取消、三进程 footprint、开/关诊断的 A/B（热 Query 点击→AX 中位数 +11.5 ms，约 0.8%） |

V1 做对的事情本设计全部保留：闭合词汇、每个 realm 只用自己的单调时钟、诊断不可改变 Job 结果、无数据、默认关闭。

### 2.2 缺口

| 缺口 | 后果 |
| --- | --- |
| 没有时间线，只有“阶段耗时”的扁平记录 | 看不出并发、排队与等待的关系（例如 Query 等槽位、Open 等 Worker 启动）；无法可视化 |
| Rust 侧没有任何日志/trace 门面（约 20 处 `eprintln!`） | Worker 内部（footer 读取、元数据解码、Page 头扫描、DataFusion 规划/执行/编码）对诊断不可见，`workerExecute` 是一个 1.5 s 的黑盒 |
| 采集只能靠环境变量 + 重定向 stderr | 普通构建无法手动开启；没有导出包；stderr 与 Host 其它输出混在一起 |
| 没有常驻的开发态视图 | 开发时感知不到掉帧与长任务；只有做实验时才知道数字 |
| UI 渲染信号只有“Job 期间最大帧间隔” | 滚动卡顿、交互响应、React 提交耗时、表格每帧渲染行数都没有测点 |
| 没有进程资源采样 | footprint 只能用 `footprint`/`ps` 手工抽样（P02 的做法） |
| 三个 realm 的时间不对齐 | V1 明确“不同进程的绝对时间不能相减”，于是无法回答“Worker 完成到 WebView 看到终态之间去了哪里” |
| 分析靠手工整理 CSV | 没有脚本从原始记录产出中位数/p95 表和两次采集的对照 |

## 3. 调研：客户端可观测性的成熟做法

### 3.1 产品级实践（用户如何采集并汇报）

| 产品 | 做法 | 对 Prisena 的启示 |
| --- | --- | --- |
| VS Code | `Developer: Startup Performance` 以表格列出 `code/*` perf marks（主进程、渲染进程、扩展宿主各自一组）；`Help ▸ Report Issue` 选 Performance Issue 时自动附带扩展清单与性能指标；`--prof-startup` 产出 `.cpuprofile`；`Developer: Show Running Extensions` 可录制扩展宿主 profile 并保存后附到 issue | mark 命名空间化（`prisena/<area>/<step>`）、按进程分组；报告流程把摘要直接贴进 issue、原始文件由用户附上 |
| JetBrains IDE | `Help ▸ Diagnostic Tools ▸ Start/Stop CPU Usage Profiling` 生成 zip 快照；`Activity Monitor` 按子系统/插件列 CPU 占比；`Help ▸ Collect Logs and Diagnostic Data` 打包日志 | 一个“诊断工具”菜单：开始/停止采集、打开实时监视、收集诊断包 |
| Figma 桌面版 | `Help ▸ Troubleshooting ▸ Toggle Web App Developer Tools`，在 Performance 面板录制后 Save profile 发给支持 | 让用户能自己录一次“性能 profile”，而不是开发者远程猜 |
| Slack 桌面版 | `Help ▸ Troubleshooting` 下有 Report Issue（自动附日志）、Restart and Collect Net Logs、Clear Cache | 报告时自动附带有界日志 |
| Chrome / Perfetto | `chrome://tracing`、Perfetto UI 本地加载 JSON/proto trace；Trace Event Format 是事实上的交换格式 | 采集格式选它，可视化不用自己做 |
| Firefox Profiler | 能导入 Trace Event Format、perf、dhat 等；加载本地文件离线分析，只有点 Share 才上传 | 第二个查看器，零成本 |

### 3.2 Tauri 生态

- Tauri 2 的 `tracing` Cargo feature 会为窗口启动、插件、`Window::eval`、事件、IPC、更新器与自定义协议处理器发 `tracing` span（[docs.rs/tauri](https://docs.rs/tauri/latest/tauri/)，当前 2.12.1；仓库锁定 2.11.5）。开启后，每次 `invoke` 的反序列化、处理与响应都有 span，可直接进入同一条时间线。它对编译时间与开销的影响需要在第 4 阶段测量。
- `devtools` feature 在 debug 构建默认开启，macOS 上依赖私有 API；release 不开。Prisena 的 `src-tauri/Cargo.toml` 使用默认 features，故开发构建已可用 Web Inspector。
- [CrabNebula DevTools](https://docs.crabnebula.dev/devtools/get-started/)（`tauri-plugin-devtools` 2.1.0，2026-03）：订阅 `tracing` 层，提供 IPC 调用/日志/配置的 Web UI。限制：它会独占日志初始化（与其它 logger 冲突）、UI 托管在外部站点（数据经本地 WebSocket 不出机，但不符合“离线、可归档”的目标）、只适合开发。结论：可以作为开发者临时工具并存，不作为本系统的基础。

### 3.3 Rust 侧的 trace 输出层

`tracing` 是门面；输出层的选择（来源：各 crate 文档与 [tracing-perfetto-file 的对照](https://docs.rs/tracing-perfetto-file/latest/tracing_perfetto_file/)）：

| 输出层 | 格式 | 依赖 | 适用 |
| --- | --- | --- | --- |
| `tracing-chrome` 0.7.2（2024-03，MIT；依赖 serde_json/tracing-core/tracing-subscriber） | Chrome JSON | 小 | 直接可用，但写文件、无上限、按线程或 async 两种视图二选一 |
| `tracing-perfetto` / `tracing-perfetto-file` | Perfetto protobuf | 中/小 | 文件更小、保留父子关系；查看器只有 Perfetto |
| `tracing-perfetto-sdk` | Perfetto SDK | 需要 C++ SDK | 过重 |
| `tracing-tracy` | Tracy 实时连接 | 需要原生查看器，可能广播到局域网 | 适合游戏式帧分析；可作为 Worker 的可选深度工具，不做默认 |
| `console-subscriber`（tokio-console） | 自有协议 | 需要 `tokio_unstable` RUSTFLAGS | 诊断 async 任务饥饿时有用；可选 |

本设计建议**自写一个很小的有界 Layer**（约 200–300 行）而不是直接用 `tracing-chrome`：需要环形缓冲、每 span 字段白名单、脱敏、跨进程合并、与 V1 记录的投影，这些 `tracing-chrome` 都没有；格式仍是 Chrome JSON，所以查看器不变。新依赖只有 `tracing`（已在图中）与 `tracing-subscriber`（`registry` + `env-filter` + `reload`），都要精确钉版本并过 `bun run format-host:check`。

### 3.4 WebView（WKWebView）能测什么

| 能力 | WebKit 现状 | 对设计的影响 |
| --- | --- | --- |
| `performance.now()` | 分辨率 1 ms（2018 年 Spectre 缓解后，[WebKit 博客](https://webkit.org/blog/8048/what-spectre-and-meltdown-mean-for-webkit/)） | 前端单次测量 ±1 ms；小于 5 ms 的段只能靠聚合统计或由 Rust 侧测 |
| `performance.mark/measure`（含 `detail`） | 支持 | 作为前端 span 门面；Safari Web Inspector 的 Timelines **不显示** User Timing（[Apple 论坛答复](https://developer.apple.com/forums/thread/113461)），所以需要自己的 HUD/导出 |
| `PerformanceObserver` `longtask` | 不支持（V1 已在 64 个 Job 上确认） | 用事件循环延迟探针近似（§5.4） |
| `long-animation-frame` | 不支持（WebKit 标准立场未定，[Interop 提案](https://github.com/web-platform-tests/interop/issues/1372)） | 用 rAF 间隔采样近似 |
| `event` / `first-input`（Event Timing） | Safari 26.2 起支持（[WebKit 26.2 发布说明](https://webkit.org/blog/17640/webkit-features-for-safari-26-2/)） | 交互延迟（输入延迟 / 处理 / 呈现延迟）优先用它；macOS 26.0–26.1 回退到手工近似 |
| `layout-shift` | 不支持 | 不做 CLS |
| 内存 API（`performance.memory`、`measureUserAgentSpecificMemory`） | 不支持 | WebContent 内存由 Host 侧按进程采样 |
| Safari Web Inspector Timelines | 支持 JavaScript & Events、Layout & Rendering、CPU、Memory、Screenshots，可导出录制 | 开发者做布局/绘制层面的深挖时用它，设计里只提供一键打开 |

### 3.5 React 19

- `<Profiler onRender>` 在任何浏览器可用：`actualDuration`、`baseDuration`、`startTime`、`commitTime`、`phase`。production 构建不回调，`react-dom/profiling` 构建回调。
- React 19.2 的 Performance Tracks（Scheduler/Components 轨道）基于 Chrome 的 `console.timeStamp` 扩展参数，只在 Chromium 可见，对 WKWebView 无效。因此 React 提交数据要由本系统自己从 `onRender` 采。
- React DevTools 独立版（`react-devtools`，WebSocket 8097）可在 Tauri/WKWebView 中连接；Tauri 当前 CSP 为 `null`，仅需在 dev 模式注入脚本。它是开发者工具，不进入采集系统。

### 3.6 macOS 原生工具

- Instruments：Time Profiler、Allocations、`os_signpost` 区间。Rust 侧没有维护良好的 `tracing` → `os_signpost` 层（`tracing-oslog` 映射到 os_activity 而非 signpost；`apple-log` 0.6 提供 `OSSignposter` 绑定但要 Swift bridge）。作为可选阶段（§9 第 6 阶段）。
- `samply`：`samply setup` 一次后可 `samply record --pid <pid>` 附加到运行中的 Host/Worker，输出 Firefox Profiler 格式；Worker 受 Seatbelt 约束，附加是否可行需实测。
- `footprint`、`proc_pid_rusage(RUSAGE_INFO_V4).ri_phys_footprint`：Activity Monitor 的“内存”列口径；Host 可用 `libc` 直接读自身与子进程，无需新依赖。WebContent 进程没有公开 API 给出 pid，只能沿用 P02 的进程清单法（开发脚本），结果标注为近似归属。

### 3.7 不采用的方案

| 方案 | 不采用的原因 |
| --- | --- |
| OpenTelemetry（`tracing-opentelemetry` + OTLP + 本地 collector/Jaeger） | 单用户本地应用没有后端；引入 collector 与 exporter 依赖与 SECURITY.md 的“无遥测”相悖；需要的只是本地文件 |
| Sentry / 任何 SaaS 性能监控 | 同上，且与“数据不出机”冲突 |
| 自研可视化 | Perfetto UI/Firefox Profiler 已覆盖时间线、火焰图、SQL 查询（PerfettoSQL）；本系统只需出标准格式与摘要表 |
| 把 V1 记录直接扩成更多字段 | 扁平记录无法表达嵌套与并发；改为 span 后 V1 记录成为投影，向后兼容 |

## 4. 设计原则

1. **默认零成本**：未开启采集时，Rust 侧 span 只付一次原子读（`tracing` 的 callsite 检查 + reload filter），WebView 侧 `diag.span()` 先读一个布尔再调 `performance.mark`；React `<Profiler>` 只在 dev/profiling 构建存在。
2. **有界**：每个 realm 的环形缓冲有上限（§5.5），超出丢最旧并计数；单次采集最长 10 分钟；导出文件有预估大小提示。
3. **无数据，分级脱敏**：L0 默认不含源路径、文件名、SQL、值、原始错误；L1 由用户在导出时勾选加入文件名与 SQL/计划文本；L2 仅 debug 构建可含完整路径。所有标识符沿用 V1 的安全标识符语法（`^[A-Za-z][A-Za-z0-9._:-]{0,95}$`）。
4. **realm 本地时钟为准，对齐只为可视化**：每个 span 的耗时仍用自己 realm 的单调时钟（V1 规则）；时间线对齐用 §5.2 的时钟配对协议，报告里跨 realm 的差值标注“对齐值 ± 偏差”。
5. **不新增权限或路径授权**：WebView 只发“开始/停止/导出”意图与自己 realm 的有界 trace 段；文件由 Host 经原生保存面板写入；Worker 不写文件，经现有控制 lane 上报有界段；Seatbelt profile 不变。
6. **一个格式、一种词汇**：事件类型在 Rust 定义并生成（`TraceEventV1`），Host 校验每个 realm 的段后再合并；span 名称是闭合列表（§6），新增测点是 Rust 改动 + `bun run wire:write`。
7. **可比较**：摘要表沿用现有研究记录的 n / 中位数 / 最近秩 p95 形式；两次采集的对照脚本要求相同 fixture 哈希与构建档。
8. **与现有验收方式衔接**：采集系统自身的开销用 V1 的 A1/B1/B2/A2 交替生命周期法测，并记入研究记录。

## 5. 架构

### 5.1 三个 realm 与数据流

```mermaid
flowchart LR
  subgraph WebView["WebContent 进程（React）"]
    D["diag 门面：performance.mark / measure + detail"]
    PO["PerformanceObserver：measure / mark / event"]
    FR["帧采样 rAF + 事件循环延迟探针"]
    RP["React Profiler（dev / profiling）"]
    WR["WebView 环形缓冲 → TraceSegment"]
    HUD[HUD（独立 React root，dev）]
    D --> PO --> WR
    FR --> WR
    RP --> WR
    WR -. 2 Hz 摘要 .-> HUD
  end
  subgraph Host["Host 进程（Tauri）"]
    TR["tracing 门面 + 自定义有界 Layer"]
    CAP["CaptureSession：开始 / 停止 / 合并 / 脱敏 / 导出"]
    V1["V1 记录投影 Layer → stderr JSON 行"]
    RES[进程资源采样 1 Hz（dev）]
    TR --> CAP
    TR --> V1
    RES --> CAP
  end
  subgraph Worker["Worker 进程（每插件一个）"]
    TW["tracing 门面 + 有界 Layer"]
    TS["TraceSegment 经控制 lane"]
    TW --> TS
  end
  WR -- "submit_trace_segment（校验）" --> CAP
  TS -- "校验" --> CAP
  CAP -- "NSSavePanel" --> ZIP[("prisena-capture-日期.zip")]
  ZIP --> UI1["Perfetto UI / Firefox Profiler"]
  ZIP --> UI2["scripts/perf/summarize-capture.ts → 摘要表"]
```

### 5.2 数据模型与时钟对齐

**事件**（`TraceEventV1`，Rust 定义，生成到 wire）：

| 字段 | 说明 |
| --- | --- |
| `realm` | `webview` / `nativeHost` / `worker` |
| `pid`、`tid` | 合并时由 Host 分配：Host 用真实 pid；Worker 用真实 pid + 插件 id 作为进程名；WebView 用约定值并以进程名标注，因为 WebContent pid 只能近似归属 |
| `ph` | `X`（完整 span，含 `dur`）、`i`（瞬时）、`C`（计数器）、`s`/`f`（flow）、`M`（进程/线程名元数据，由合并器生成） |
| `name`、`cat` | 闭合词汇（§6）；`cat` 为 `open` / `query` / `render` / `ipc` / `worker` / `resource` |
| `ts`、`dur` | 微秒；`ts` 为该 realm 单调时钟相对采集开始的值，合并时按时钟配对换算为 Unix 微秒 |
| `args` | 白名单字段：`jobId`、`attemptId`、`providerId`、`epochReference`、`bytes`、`rows`、`batches`、`calls`、`outcome`、`safeCode`、`units`，以及 §6 逐测点列出的数值属性；不接受其它键 |
| `flowId` | 用 `jobId` 或 `attemptId` 派生，让 Perfetto 画出 WebView→Host→Worker→Host→WebView 的箭头 |

**时钟配对协议**：采集开始时，Host 记录 `(SystemTime, Instant)`；向 WebView 与每个 Worker 发送“采集开始”，各自回传 `(wall_now_micros, mono_now)`（WebView 为 `Date.now()` 与 `performance.now()`；Worker 为 `SystemTime` 与 `Instant`）；采集结束再配对一次。合并器用开始配对把各 realm 的单调时间换算为 Unix 微秒，用结束配对算出残余漂移并写入 `metadata.clockDrift`。同机三个进程共享一个墙钟，误差来源只有 WebView 的 1 ms 分辨率与往返延迟，报告中跨 realm 差值标注 `±2 ms`。V1 的 realm 内耗时不受影响，仍是权威数字。

### 5.3 Rust：Host 与 Worker

- **门面**：`tracing::span!`/`info_span!`/`event!`，字段只用白名单键。`#[instrument]` 不用在热循环；Parquet 捕获的热循环只在 Row Group 完成时发一个 `C` 计数器（沿用“以完成的 Row Group 为单位发布进度”）。
- **新 crate `prisena-diagnostics`**（engine-free，Host 与 Worker 共用；要通过 `format-host:check` 的依赖门禁）：
  - `BoundedTraceLayer`：实现 `tracing_subscriber::Layer`，span 关闭时写入环形缓冲（按 realm 上限），字段白名单与安全标识符校验在写入时做；
  - `CaptureSession`：开始/停止、时钟配对、从三个来源收段、合并、脱敏、序列化为 Chrome JSON、生成摘要；
  - `RecordProjectionLayer`：把 §6 中标记为 V1 阶段的 span 关闭投影成现有 `PluginPerformanceRecord`，保持 `PRISENA_TRACE_PLUGIN_PERF` 的 stderr 行为与现有测试、研究脚本兼容；
  - `ResourceSampler`（`cfg(debug_assertions)` 或 dev feature）：每秒读自身与 Worker 子进程的 `ri_phys_footprint`、`ri_lifetime_max_phys_footprint`、CPU 时间，写成 `C` 事件。
- **订阅器装配**：`tracing_subscriber::registry().with(reload_layer(BoundedTraceLayer)).with(RecordProjectionLayer)`，默认 filter 为 `off`；开始采集时经 `reload::Handle` 把 filter 切到 `prisena=trace,tauri=info`（dev 构建可含 `tauri` 的 IPC span）。
- **Worker 段上报**：采集模式下，Worker 的 `BoundedTraceLayer` 定期（每 Job 终态或每 250 ms）把新 span 打包成 `TraceSegment`（≤ 16 KiB，每 Job ≤ 64 段，超限 `truncated`）经控制 lane 送 Host，复用 `JobSnapshot` 的可选诊断字段路线（与 `worker_timing` 同类，不改变 Job 状态）。这需要更新 protobuf 描述符摘要，按仓库的 protoc 33.4 流程重新生成。替代方案（Worker 写 scratch 目录文件、Host 导出时读取）不改协议，但依赖 scratch 生命周期，作为备选记录。
- **Tauri IPC span**（dev）：在 `src-tauri` 增加 `diagnostics-ipc` feature 启用 `tauri/tracing`；release 不开。它让每次 `invoke` 的反序列化、处理、响应与 Channel 消息有 span，正好补上 `resultBridge` 内部的分解。
- **日志**：Host 的 `eprintln!` 改为 `tracing::warn!/info!`；采集包内含最近 2,000 条无数据日志事件；不新增磁盘日志文件（ADR-0019 的方向：不做 ad hoc 持久化）。

### 5.4 WebView

- **`src/diagnostics/diag.ts`**：`span(name, args)` 返回 `end(extra?)`，内部 `performance.mark(start)` + `performance.measure(name, {start, end, detail})`；未开启时直接返回空函数。`detail` 只放白名单字段。现有 `editorWindows.ts` 的 `prisena/editorWindow/*` mark 归入同一命名空间。
- **采集层**：`PerformanceObserver({entryTypes: ['measure', 'mark', 'event']})`（按 `supportedEntryTypes` 过滤）把条目转成 `TraceEventV1` 写入环形缓冲；停止采集或缓冲过半时经 `submit_trace_segment` 发给 Host（与 V1 的快照命令同样的校验与拒绝规则）。
- **帧采样**：采集或 HUD 开启时跑 rAF 循环，记录每帧间隔为 `C` 事件 `frame.interval`；间隔 > 50 ms 记一个 `i` 事件 `frame.long`，`args` 带当时的 `activeJobs`、`lastInteraction`（控件类型 + `data-diag-surface` 标签，不含内容）。文档不可见时停止。
- **事件循环延迟探针**（替代 Long Tasks API）：每 100 ms 一个 `setTimeout` 心跳，实际触发延迟超过 50 ms 记 `task.long.approx`（延迟即任务长度的下界）。常驻成本可忽略；dev 构建常开，release 仅采集期间。
- **交互延迟**：支持 Event Timing 的 WebKit 上用 `event` 条目（`durationThreshold: 16`），得到输入延迟 / 处理 / 呈现延迟三段；不支持时，在根元素捕获阶段记 `pointerdown`/`keydown`/`click` 的 `timeStamp`，处理结束后 `requestAnimationFrame(() => setTimeout(measure, 0))` 近似“到下一帧”。两者都只记事件类型与 surface 标签。
- **React 提交**：`<DiagProfiler id>` 包住 Workbench 外壳、Pane 内容、Document 页、`ArrowGrid`/`VirtualTable`、Outline、Plan 视图、SQL 编辑器；`onRender` 写 `react.commit` span（`actualDuration`、`baseDuration`、`phase`）。production 构建自动无回调；新增 Vite `profiling` 模式（`react-dom` → `react-dom/profiling`）用于接近 release 的前端性能构建。
- **表格**：`VirtualTable` 在每次渲染记 `grid.render`（可见行数、总行数、列数、overscan）；滚动期间的帧采样加 `scrolling` 标签；`ArrowGrid` 的单元格格式化经 `react.commit` 的 `actualDuration` 体现，不单独在单元格里打点。
- **结果解码**：把 V1 的 `jsonDecode` 拆成 `result.parse`（`JSON.parse`）与 `result.validate`（生成的 ajv 校验器）；Arrow IPC 解码记 `tabular.decode`（rows/batches/bytes）。大文档的校验耗时目前完全不可见。
- **HUD**：独立 `createRoot` 挂在固定容器上，`pointer-events: none`，2 Hz 从环形缓冲读摘要；不进入 Workbench 的 React 树，避免干扰 Profiler 数据。内容：最近 1 s 帧间隔 p95/最大值、近似长任务计数、最近交互延迟、最近一次 Open/Query 的分段条（WebView dispatch → Host dispatch → Worker execute → finalize → fetch → decode/validate → publish → commit → frame）、三个进程 footprint、进行中的 Job 数、丢弃事件数、采集状态。

### 5.5 采集会话与边界

| 项 | 值（初始建议，待测量后调整） |
| --- | --- |
| 开启方式 | release：`Help ▸ Performance Capture ▸ Start / Stop & Export…`；dev：`Develop` 菜单 + 快捷键（由所有者定）；两者都可用 `PRISENA_TRACE_PLUGIN_PERF=capture` 从启动即开（自动化用） |
| 环形缓冲 | WebView 20,000 事件；Host 50,000；每个 Worker 20,000；超出丢最旧并计数 |
| 时长 | 10 分钟自动停止并提示导出 |
| 导出 | Host 经 NSSavePanel 写 `prisena-capture-<日期时间>.zip`；WebView 不提供路径 |
| 包内容 | `trace.json`（Chrome JSON，含 `metadata`：构建标识 `BUILD_ID`、Git 提交、应用版本、macOS 版本、机型、CPU 数、内存、显示缩放与刷新率、WebKit 版本、脱敏级别、时钟漂移）、`summary.md`/`summary.json`（§6 测点的 n/中位数/p95）、`environment.json`、`settings.json`（非密的 Resource/Query 设置快照）、`log.txt`（有界无数据日志）、`README.md`（如何在 Perfetto 打开、包含/不包含什么） |
| 状态指示 | 采集中在 Status Bar 显示录制标记；停止后显示导出入口 |
| 失败语义 | 任一 realm 的段校验失败只丢该段并在 `metadata.rejectedSegments` 计数，不影响其它 realm，更不影响 Job |

### 5.6 汇报流程

1. 用户开启采集、复现、停止并导出 zip。
2. 导出对话框显示脱敏级别与包含项；L1（文件名、SQL、计划文本）需显式勾选。
3. `summary.md` 可直接粘贴进 GitHub issue；应用提供“复制摘要”与“新建 issue”（打开预填标题与摘要的 `gh`/URL，zip 由用户手动附加，沿用 [issue-tracker.md](../agents/issue-tracker.md) 的仓库约定；仓库目前没有 `.github/` 模板目录，是否增加由所有者定）。
4. 开发者用 Perfetto 打开 `trace.json`，用 `scripts/perf/summarize-capture.ts` 重算表格，用 `scripts/perf/compare-captures.ts` 与基线对照（要求相同 fixture 哈希、构建档、机型）。

## 6. 三条链路的测点定义

列中“现状”的 V1 表示已有阶段（名称保留为投影）；“新增”表示本设计新增。所有 span 的 `args` 只允许该行列出的数值属性与 §5.2 的公共键。

### 6.1 打开文件（Open）

| # | realm | span / 事件 | 现状 | 属性 | 说明 |
| --- | --- | --- | --- | --- | --- |
| 1 | webview | `open.intent` | 新增 | `source=menu/picker/openLatest/drag` | 用户动作到调用 Open；原生 picker 弹出期间不计 |
| 2 | webview | `open.dispatch` | V1 `dispatch` | — | 前端调用到 Host 回应 |
| 3 | nativeHost | `host.open.dispatch` | V1 `nativeDispatch` | — | 命令入口到提交完成 |
| 4 | nativeHost | `worker.ensure` → `worker.spawn`、`worker.hello` | 新增 | `cold=true/false` | 懒启动：`--describe`、posix_spawn、Hello；热 Open 时只剩一次查表 |
| 5 | nativeHost | `source.open` | 新增 | `bytes`（文件长度） | Host 打开描述符并经 `SCM_RIGHTS` 送达（ADR-0165） |
| 6 | nativeHost | `job.submit` | 新增 | — | 控制 lane 上的提交往返 |
| 7 | worker | `job.queue.wait` | 新增 | `class=open` | 从接收到获得执行许可的等待（区分“慢”与“排队”） |
| 8 | worker | `job.execute` | V1 `workerExecute` | — | 适配器整体 |
| 9 | worker | `source.attach` | 新增 | — | 接收描述符、`fstat` 修订号 |
| 10 | worker | `parquet.footer.read` | 新增 | `bytes` | footer 与元数据源读取（含读前预取，按既有记账规则） |
| 11 | worker | `parquet.metadata.decode` | 新增 | `rowGroups`、`columns` | thrift 解码 |
| 12 | worker | `parquet.structure.capture` + 计数器 `capture.units` | 新增 | `units`、`totalUnits`、`pages`、`deliveredBytes` | Page 头扫描；计数器只在每个 Row Group 完成时发 |
| 13 | worker | `document.publish` | 新增 | `pages`、`outlineNodes`、`bytes` | Inspection Document 构造与序列化 |
| 14 | worker | `job.finalize` | V1 `workerFinalize` | `bytes` | 结果校验/发布记账 |
| 15 | nativeHost | `host.job.watch`、事件 `channel.submitted/progress/terminal` | V1 `nativeWatch` | `readings` | 一个 Job 的观察与推送 |
| 16 | nativeHost | `host.result.fetch` | V1 `nativeFetch` | `bytes` | 批量 lane 读取、校验、成帧 |
| 17 | webview | `job.events`、`result.bridge`、`result.parse`、`result.validate`、`result.pluginDecode`、`result.ack` | V1（`jsonDecode` 拆为 parse/validate） | `bytes` | 终态到可用对象 |
| 18 | webview | `state.publish`、`render.commit`、`render.firstFrame`、`feedback.commit`、`feedback.firstFrame` | V1 | — | reducer 发布、真实内容 commit、帧机会；加载页反馈 |

端到端读数：`open.intent` → `render.firstFrame`（对齐值），同时保留 V1 的各 realm 本地值。

### 6.2 Query

| # | realm | span / 事件 | 现状 | 属性 | 说明 |
| --- | --- | --- | --- | --- | --- |
| 1 | webview | `query.intent` | 新增 | `trigger=button/shortcut` | 用户触发到 dispatch |
| 2 | webview | `query.dispatch` | V1 `dispatch` | — | |
| 3 | nativeHost | `host.query.dispatch` | V1 `nativeDispatch` | — | 含准入与设置快照冻结 |
| 4 | worker | `job.queue.wait` | 新增 | `class=query`、`window=ordinal` | 等槽位/配额（ADR-0169 的预留与轮转） |
| 5 | worker | `query.parse` | 新增 | — | SQL 解析与只读守卫 |
| 6 | worker | `query.plan.logical`、`query.plan.optimize`、`query.plan.physical` | 新增 | `tables`（计数）、`partitions` | 三段规划 |
| 7 | worker | `metadata.table.build` | 新增 | `table=rowGroups/columnChunks/pages`、`columns`、`rows` | 元数据表按投影构造（#592 之后只建投影列） |
| 8 | worker | `query.execute.stream` + 计数器 `query.batches`、`query.rows` | 新增 | `rows`、`batches`、`peakReservation` | 流式执行与排空；峰值取自现有内存池账 |
| 9 | worker | `query.result.encode` | 新增 | `bytes`、`retainedRows`、`retainedBatches` | Arrow IPC 编码与保留 |
| 10 | worker | `query.metrics.collect` | 新增 | `operators` | 从精确执行计划收集指标（现有逻辑） |
| 11 | worker | `job.execute`、`job.finalize` | V1 | `bytes` | |
| 12 | nativeHost | `host.job.watch`、`host.result.fetch` | V1 | | |
| 13 | webview | `result.bridge`、`tabular.decode` | V1 / 新增 | `rows`、`batches`、`bytes` | Arrow IPC 解码 |
| 14 | webview | `run.publish`、`render.commit`、`render.firstFrame` | V1 | | Run Summary |
| 15 | webview | `grid.render` | 新增 | `visibleRows`、`columns` | 结果表首次可见渲染 |
| 16 | webview/nativeHost | `cancel`、`cancelControl`、`cancelDrain`、`cancelFeedback*` | V1 | | 取消链路不变 |
| 17 | 引用 | `runId`（不透明） | 新增 | — | 采集只引用 Run；L0 复制每类算子的 `elapsed_compute` 与 `output_rows` 合计（不含列名），L1 含计划文本 |

### 6.3 UI 渲染

| 信号 | 来源 | realm | 说明 |
| --- | --- | --- | --- |
| `frame.interval`（计数器）与 `frame.long`（瞬时） | rAF 采样 | webview | 采集/HUD 期间；长帧带 `activeJobs`、`lastInteraction`、`surface` |
| `task.long.approx` | 事件循环延迟探针 | webview | WebKit 没有 Long Tasks API 的替代；值为下界 |
| `interaction` | Event Timing（26.2+）或捕获阶段近似 | webview | `type`、`surface`、输入延迟/处理/呈现三段（Event Timing 才有） |
| `react.commit` | `<DiagProfiler>` | webview | dev/profiling 构建；按 surface 聚合 p95 |
| `grid.render`、`grid.scroll`（标签） | `VirtualTable`/`ArrowGrid` | webview | 每帧渲染行数、列数、overscan、滚动期间帧间隔 |
| `editorWindow.*` | 现有 mark | webview | 纳入同一命名空间 |
| `visibility`、`resize`、`window.focus` | DOM 事件 | webview | 瞬时事件，解释帧间隔异常 |
| `ipc.*` | `tauri/tracing` | nativeHost | dev 构建；每次 invoke/Channel 消息的处理与响应 |
| `process.footprint`、`process.cpu` | ResourceSampler | nativeHost | Host 与 Worker 由 pid 精确；WebContent 近似归属 |

不可测/不做：合成器呈现时间戳（WKWebView 无 API；V1 的“帧机会”语义保留）、布局抖动计数（用 Web Inspector 手工看）、CLS。

## 7. 安全与隐私

- 与 [SECURITY.md](../../SECURITY.md) 一致：无遥测、无网络；导出只经用户动作与原生保存面板；WebView 不提供路径，不新增 Tauri 权限。
- 事件 schema 由 Rust 定义并生成校验器；Host 对 WebView 段与 Worker 段都做与 `submit_plugin_performance_snapshot` 同等级的校验（白名单字段、安全标识符、大小上限），拒绝时不回显任何调用方文本。
- 脱敏级别写进 `trace.json` 的 `metadata`，摘要表也标注；L1 的 SQL/计划文本在导出对话框中明示。
- Worker 的 Seatbelt profile 不变：它不写文件，只经控制 lane 上报有界段。
- 私有 API：release 构建不启用 `devtools`（Tauri 默认即如此）；WebContent pid 归属只在开发脚本中做，不进产品代码。
- 凭据相关的 span（credential wait）只记录时长与 `outcome`，不记录 Connection 名称或任何密文相关字段。

## 8. 开销与验证

| 项 | 目标 | 验证方法 |
| --- | --- | --- |
| 关闭态 | 热 Query 的点击→AX 中位数变化 ≤ 1 ms；Open 适配器执行不变 | 复用 V1 的 A1/B1/B2/A2 交替生命周期法 |
| 采集态 | 热 Query 点击→AX 中位数增加 ≤ 1%（V1 实测 0.8% 的记录为参照）；Worker `job.execute` 增加 ≤ 1% | 同上，对比 L0 采集与关闭 |
| rAF 采样 | 仅在可见且采集/HUD 开启时运行 | 单元测试覆盖隐藏/关闭时停止 |
| 事件循环探针 | 每 100 ms 一次空回调 | 以采集本身测量其 `task.long.approx` 不出现 |
| 内存 | 三个环形缓冲合计 < 32 MiB（按事件平均 200 B 估） | 导出时报告实际大小 |
| 校验 | 每个 realm 的段拒绝路径有单元测试，含敏感字段注入用例（沿用 V1 测试模式） | Bun 与 Rust 单元测试 |

## 9. 实施计划（每阶段一个 PR）

| 阶段 | 范围 | 完成条件 |
| --- | --- | --- |
| 0 | ADR 与文档 | ADR-0170：采用 `tracing` 门面与 `tracing-subscriber`（精确钉版本）、Chrome Trace Event JSON 作为采集契约、三级脱敏、Worker 诊断段经控制 lane 上报；更新 `docs/ARCHITECTURE.md`、`docs/PLUGINS.md`、`SECURITY.md`（遥测政策不变）、`DESIGN_DECISION.md` 索引；新建 `docs/DIAGNOSTICS.md` 骨架 |
| 1 | Rust 核心 | `prisena-diagnostics` crate：`BoundedTraceLayer`、`CaptureSession`、Chrome JSON 写出、`RecordProjectionLayer`；Host 装配订阅器并把 `plugin_performance.rs` 的发射改为投影；`PRISENA_TRACE_PLUGIN_PERF` 行为与现有测试不变；`format-host:check`、Clippy `-D warnings` 通过 |
| 2 | Worker 测点与上报 | Worker 运行时与 Parquet 适配器的 §6.1/§6.2 span；`TraceSegment` 有界上报；描述符摘要更新；spawned Worker 的 ignored 测试覆盖一次 Open + Query 的段完整性 |
| 3 | WebView 与采集会话 | `src/diagnostics/`（`diag`、采集层、帧采样、事件循环探针、交互延迟）；V1 上下文迁到 span 并保留记录投影与现有 Bun 测试；`TraceEventV1` 生成；`start/stop/export` 命令与 Help 菜单；Status Bar 指示；导出 zip |
| 4 | Developer 层 | HUD；`Develop` 菜单（HUD、Web Inspector、复制 pid、开始/停止采集）；`diagnostics-ipc` feature 启用 `tauri/tracing`；`<DiagProfiler>` 与 Vite `profiling` 模式；`ResourceSampler` |
| 5 | 分析工具与基线 | `scripts/perf/summarize-capture.ts`、`compare-captures.ts`；`docs/DIAGNOSTICS.md` 完整（用户采集与汇报流程、开发者使用、字段表）；用新系统在 P02 的 96,000 × 128 fixture 上重做一次冷/热 Open、Preview、Query 基线与开销 A/B，写入带日期的研究记录 |
| 6（可选） | 深挖工具 | dev-only 的场景回放（打开 fixture → Preview → Query → 滚动表格）产出可比采集；`os_signpost` 层（Instruments）；`tokio-console` feature；`samply` 对 Seatbelt Worker 的可行性记录 |

每个 PR 写明“未做原生 GUI（WKWebView）验收”或附验收记录；行为变更按 [Local Acceptance](../LOCAL_ACCEPTANCE.md)。依赖改动与锁文件在同一 PR 审阅。

## 10. 需要所有者决定的事

1. 是否接受引入 `tracing-subscriber`（`tracing` 已在依赖图中）并为此写 ADR-0170；精确版本由第 0 阶段核对锁文件后钉定。
2. 采集格式：Chrome JSON（本文建议；文本、可 diff、两个查看器、无新依赖）还是 Perfetto protobuf（文件更小，需要 `prost` 定义，只有一个查看器）。
3. 手动采集入口是否进入 release 构建的 Help 菜单（本文建议是，这是“用户汇报”的前提），还是只在 dev 构建。
4. L1 脱敏（文件名、SQL、计划文本）是否允许在 release 构建中勾选。
5. dev 构建是否默认启用 `tauri/tracing`（编译时间与 IPC 开销待第 4 阶段测量后再定）。
6. Worker 段上报走协议字段（需更新描述符摘要）还是 scratch 文件（不改协议）。
7. 快捷键与菜单文案；是否为 GitHub 增加性能问题 issue 模板。

## 11. 来源

调研于 2026-10-05 进行；仓库事实取自提交 `fe53be59`。

- Tauri crate features（`tracing`、`devtools`）：<https://docs.rs/tauri/latest/tauri/>
- CrabNebula DevTools：<https://docs.crabnebula.dev/devtools/get-started/>，<https://docs.crabnebula.dev/devtools/troubleshoot/log-plugins/>，<https://crates.io/crates/tauri-plugin-devtools>
- `tracing-chrome`：<https://lib.rs/crates/tracing-chrome>；输出层对照：<https://docs.rs/tracing-perfetto-file/latest/tracing_perfetto_file/>；`tracing-tracy`：<https://docs.rs/tracing-tracy/latest/tracing_tracy/>
- Perfetto 对 Chrome JSON 的支持与限制：<https://perfetto.dev/docs/getting-started/other-formats>；Trace Event Format：<https://docs.google.com/document/d/1CvAClvFfyA5R-PhYUmn5OOQtYMH4h6I0nSsKchNAySU>
- Firefox Profiler 导入格式：<https://profiler.firefox.com/>
- WebKit：Event Timing/LCP 自 Safari 26.2：<https://webkit.org/blog/17640/webkit-features-for-safari-26-2/>；Long Animation Frames 现状：<https://github.com/web-platform-tests/interop/issues/1372>；`performance.now()` 1 ms：<https://webkit.org/blog/8048/what-spectre-and-meltdown-mean-for-webkit/>；Web Inspector 不显示 User Timing：<https://developer.apple.com/forums/thread/113461>
- Chrome 性能面板扩展 API 与 React 19.2 Performance Tracks：<https://developer.chrome.com/docs/devtools/performance/extension>，<https://developer.chrome.com/blog/new-in-devtools-134>
- React DevTools 独立版：<https://www.npmjs.com/package/react-devtools>；Tauri 下的用法：<https://eikowagenknecht.com/posts/using-react-devtools-with-tauri-v2-and-vite/>
- VS Code 性能问题流程：<https://github.com/microsoft/vscode/wiki/performance-issues>
- JetBrains 诊断工具：<https://intellij-support.jetbrains.com/hc/en-us/articles/207241235-Reporting-performance-problems>，<https://www.jetbrains.com/help/idea/activity-monitor.html>
- Figma 录制性能 profile：<https://help.figma.com/hc/en-us/articles/360041468414-Record-a-performance-profile>；Slack 故障排查菜单：<https://slack.com/help/articles/205138367-Troubleshoot-connection-issues>
- `samply`：<https://akmatori.com/blog/samply-cpu-profiler-firefox>；macOS footprint 口径：<https://mackenzie-serres.net/libproc-rs/libproc/libproc/pid_rusage/struct.RUsageInfoV4.html>
- `tracing-oslog`：<https://github.com/Absolucy/tracing-oslog>；`apple-log`：<https://docs.rs/apple-log/latest/apple_log/>
