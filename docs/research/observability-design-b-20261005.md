# Prisena 可观测性设计 B：有界录制器与离线诊断报告

日期：2026-10-05。状态：独立备选设计，尚未实施；本次只新增本文。
范围：UI 渲染、Query、打开文件；开发时持续监测，以及用户手动录制、导出、汇报。
输入基线：Lead 在 `fe53be59` 核实的事实，以及下列仓库现行契约；不是新的 native acceptance。
独立性：先完成 B 主体初稿，再阅读 A；对比放在文末，主体不为求同而调整。

## 1. 先定方案

B 采用产品专用的 **typed recorder**：WebContent、Host、Worker 各自记录有界、安全的观测，Host 汇聚；停止后导出离线报告和 Chrome Trace Event JSON。
它回答“时间花在哪里、卡顿伴随什么、还有哪些盲区”，不建立全应用日志平台，也不承诺 release 性能 SLA。
所有诊断默认关闭；开发者可显式开启持续监测；用户录制默认 30 秒、硬上限 120 秒。停止录制不停止 Job。

关键选择：

1. 保留 V1 的闭合字段原则，扩成独立诊断 schema；业务代码调用 typed facade，不接自由文本日志。
2. 先复用现有 Worker 终态计时；深层测点走独立、可丢弃的继承 datagram socket，不增加 Job protobuf 字段。
3. 采集在内存完成；Host 冻结后才写用户选定的本地目录，不在持续监测中滚动写磁盘。
4. 标准 JSON trace 只是导出投影；canonical records 保留测量定义、缺失和时钟误差，避免查看器图形成为唯一证据。
5. 常规构建保留 commit/帧机会探针；React render 耗时只在专门 profiling 开发构建测，不替换正常构建。

理由是 Prisena 已有安全诊断底座，当前更缺测点、关联和可汇报的交付物；代价是要维护自己的窄 schema、录制状态机和离线分析规则。
现有基线见 [V1 诊断](plugin-performance-diagnostics-v1.md)，权限与进程边界见 [SECURITY.md](../../SECURITY.md) 和 [PLUGINS.md](../PLUGINS.md)。

## 2. 客户端实践如何影响 B

以 Lead 已核实的第一方客户端实践为输入，不把工具功能直接等同于 Prisena 的能力：

| 实践 | B 采纳的产品机制 | 选择理由与代价 |
| --- | --- | --- |
| [VS Code](https://github.com/microsoft/vscode/wiki/Performance-Issues) 的性能表与 Performance Issue 附件 | 默认先读阶段表、版本和完整性；再打开时间线 | 汇报者不必读火焰图；需要维护稳定的摘要定义 |
| [JetBrains Activity Monitor](https://www.jetbrains.com/help/idea/activity-monitor.html) 与[手动快照](https://intellij-support.jetbrains.com/hc/en-us/articles/207241235-Reporting-performance-problems) | 将持续监测和一次录制分开 | 平时开销可控；刚开启时无法追溯之前的卡顿 |
| [Figma](https://help.figma.com/hc/en-us/articles/360041468414-Record-a-performance-profile) 的录制 profile 支持流程 | “开启—复现—停止—预览—导出”五步 | 操作直接；用户得再次复现问题 |
| [Slack](https://slack.com/help/articles/205138367-Troubleshoot-connection-issues) 的手动收集 Net Logs、停止并附包给支持 | 包内给出复现模板和诊断覆盖 | 减少往返；B 不采网络/常规日志，信息较少 |

B 的推论：优秀客户端首先提供可解释的本地记录和明确录制动作，统一日志框架不是交付这一体验的前提。
外部查看器选 Perfetto 的离线部署；它支持 Chrome JSON 的 complete、instant、counter、flow 等事件。[格式支持](https://perfetto.dev/docs/getting-started/other-formats)
应用不加载在线查看器、不创建上传链接；开发者自行准备离线工具，报告自身仍可直接读。

## 3. 三个 realm 与汇聚

```mermaid
flowchart LR
  W[WebContent：各窗口的内存环] -->|有界 batch；owner 代转 Editor| H[Host：诊断控制器与全局预算]
  N[Host：本地阶段与进程采样] --> H
  R[Worker：本地阶段与汇总] -->|可选非阻塞 datagram| H
  H -->|停止后冻结；原生保存面板| E[本地目录：摘要、manifest、records、trace]
```

| realm | 采集内容 | 不采内容与代价 |
| --- | --- | --- |
| WebContent | 业务交互处理、decode/ajv、reducer、commit、可见 rAF 间隔、网格批次 | 无 DOM 快照、输入字符、单元格、完整组件树；无法还原用户画面 |
| Host | admission/startup、descriptor 授予、结果组帧、IPC 返回前准备、lane 累计字节、CPU/footprint | 无源路径、凭据、网络地址；无法靠报告重开同一源 |
| Worker | 已有 execute/finalize；新增 Open capture、Query planning/execute/encode、资源采样 | 无计划文本、schema 名称、SQL、值、原始错误；不是引擎 CPU profiler |

“三进程”是角色模型：每个 plugin 有一个共享 Worker；多个 WebView realm 不保证对应多个 WebContent OS 进程。
Host 已知自己的 PID 和它启动的 Worker PID，可在 native 内部以 1 Hz 读取 `proc_pid_rusage` 的 `ri_phys_footprint` 与累计 CPU 时间差；失败标 unavailable。
导出使用合成 process ID，PID 不发给 WebView；CPU 时间除以本地 elapsed 后报告“单核等价值”，不暗示小于 100%。
WebContent 没有公开 PID API，默认报告只写 `webContentMemory=unavailable`；不以进程列表猜测作为正式测量。
Host 的资源/lane 数据是共享进程区间，不能归因成某个 Query 的资源消耗；报告明确标注其他 Workspace 可同时活动。

### 3.1 独立控制与生命周期

拟新增 `DiagnosticsController`，状态为 `Off → Watching / Recording → Stopping → Frozen → Off`；任何异常都可降级为 `Off` 或部分 `Frozen`。
应用级同时只允许一个 Recording；原生菜单选择当前 Workspace owner，包含其 Editor Windows；不会采集其他 owner 的业务事件。
Watching 仅在开发者显式启动后持续更新，保留最近 30 秒；开始 Recording 时清空细节环，不把此前观察静默加入用户报告。
Workspace 关闭即停止所属录制，Worker epoch 变化只结束对应轨道；不重开源、不重试 Job、不为诊断杀 Worker。
Frozen 最多保留一份、10 分钟；关闭或到期清除。持续监测可恢复，但全局预算包含冻结副本，不双倍无界保留。

首次 PR 只汇聚已有 Worker terminal timing，深层字段标 `unavailable`，不能推算成 planning/execute。
后续在 spawn 时可选继承一个 `AF_UNIX/SOCK_DGRAM` socketpair，作为单独的诊断通道；不复用来源 descriptor lane、stdout/stderr 或 gRPC。
Host 发闭合 `Begin / Stop / ClockProbe`；Worker 发记录 batch/汇总。每包最多 4 KiB，双向非阻塞，满/断/畸形时丢弃并计数。
它不给 Worker 新路径、源 descriptor、网络权或 sandbox extension；带新实现的进程启动时预建冷通道以支持中途开启，Off 时不启动采集任务；失败则本次 epoch 缺测。
既有 Worker 在本次启动已带通道时即可中途开启，不为录制重启；冷通道的固定 FD/内存成本单独计量。
通道与 build identity/epoch 绑定，接受固定版本与闭合字段；无法建立通道时仍按普通路径启动 Worker，诊断缺失而 Job 正常。
每个发送点只 try-send；接收任务有速率/字节预算，超限关闭诊断端点而不 fence 业务连接。取消/drain 不等待这个任务。
`Begin/Stop` 带 capture generation 且幂等；Recording 的本地 TTL 不超过 120 秒，Watching 以 30 秒 lease 续期，丢 Stop/owner 退出也能自行清除。
只在 capture 内开始的 scope 有完整起点；开始时已运行或截止仍运行的 scope 标 partial，不补造 start/end，不延迟 Job。
接收拒绝 `MSG_TRUNC/MSG_CTRUNC`、未知字段和 ancillary data；意外 `SCM_RIGHTS` 逐个关闭，不把传入 FD 当源授权。
Host 从真实通道绑定 provider/epoch，从已接受 Job 映射绑定 owner/attempt；不信任 Worker 自报其他 owner。
当前 Worker 拒绝额外继承 FD，B3 必须同步改参数解析、FD 白名单与 close-on-exec；仅加 Host `dup2` 无法成立。[native.rs](../../crates/prisena-format-worker-runtime/src/native.rs)
必须 native 验证 Seatbelt 下的继承 socket 双向通信；这是拟新增的私有协议，需要 ADR，不是现有能力。

### 3.2 关联但不扩张业务身份

内部复用现有 `openRequestId / attemptId / jobId / epochReference / providerId`；这些只供关联，不授予业务权限。
Host 维护有界的诊断映射：`capture → owner → presentation realm → attempt → Job → Worker epoch`，最多 1,024 个 attempt、2,048 个 Job。
容量满时停止新增关联并标记 `correlationDropped`；不延长 Session/Run 生命周期，不在映射中持有 payload 或 Arc 执行计划。
同一 Query 从 owner 发起、在 Editor 呈现时，保留同一 attempt/Job，并分别记录发起 realm 与呈现 realm。
Editor 只向既有 owner bridge 提交闭合观察；Host 校验 owner/child 目录，child 不获得 Workbench、源 authority 或诊断保存权限。
探针显式注入实际呈现 document 的 visibility、clock/rAF；移窗时使旧探针失效，新 presentation 只记录真实观察，不能用隐藏 owner 判定可见 child。
收集批次按 realm generation 与 sequence 去重；Owner 退出、opener 丢失或 reload 后的晚到批次直接拒绝并记缺失。
导出时将所有业务身份映射成报告内稠密编号；不输出原生窗口 label、既有 handle 或长期机器/用户 ID。

### 3.3 时钟：误差必须进入交付物

每个 realm 只用自身 monotonic clock 计算 duration；WebContent 用 `performance.now()`，native 用进程本地 monotonic clock。
canonical record 存 `localStart / localDuration / clockGeneration`；Host 时间线以录制开始为零，不导出日历时间。
用诊断通道做四时间戳校准：Host 发送 `h0`，realm 收到 `r1`、回送 `r2`，Host 收到 `h3`。
换算为相同单位后，realm 相对 Host 的偏移位于 `[r2-h3, r1-h0]`；取中点用于绘图，半区间加时钟量化作为 uncertainty。
开始时最多 8 次、后续每 30 秒一次；同一 generation 选有效最窄区间，预算也计入诊断 batch，不持续 ping。
区间异常或发生 sleep/wake、reload 时失效并重校；同步不了仍保留本地 duration，轨道不做假精确叠放。
WebKit 1 ms 分辨率是已核实的当前约束；小于量化误差的耗时显示 `<1 ms`，不靠转成微秒制造精度。
若 uncertainty 超过 5 ms，摘要禁用跨 realm 阶段差值；即便小于 5 ms，也不用差值宣称“纯 IPC 序列化时间”。
Flow 箭头表达已有事件的因果关联，不能证明 GPU 呈现；V1 仅有 duration 的记录另列汇总，不倒推出不存在的绝对起点。

## 4. 门面、格式与不选项

建议在 engine-free 的窄诊断模块定义 Rust 闭合类型；Host graph 继续过 `format-host:check`，不能借此引入 DataFusion。
门面只有 `enabled / scope / instant / counter / finish`；scope 只存阶段 enum、时间与短 token，不接受格式化字符串或泛型 payload。
关闭时第一处分支直接返回，不能先读时钟、构造对象/字符串再检查；启用时 thread-local 有界暂存、try-send，没有业务线程等待。
TypeScript 门面收集同一语义；跨 WebView 的 request/reply/batch 类型由 Rust 定义并 `wire:write` 生成，仍用生成 validator。
V1 记录可经白名单 adapter 映射；迁移中不同时启用 stderr V1 与新 recorder，防止重复和双倍开销。
`performance.mark/measure` 仅是开发者可选镜像，按命名空间主动清理，不作为独立永久缓冲或 Safari Timelines 可见性的承诺。

| 候选 | B 的选择 | 理由与代价 |
| --- | --- | --- |
| `tracing` + subscriber/export layer | 暂不作为性能采集门面；未来普通日志单独评估 | 默认字段捕获和第三方 span 难兑现无数据；失去生态 span 自动接入，需要手布少量测点 |
| Tauri `tracing` feature | 暂不开；用应用 facade 周边阶段 + 原生工具补查 | 自动 IPC span 的字段、开销需独立审核；没有框架内部序列化的精确分解 |
| OpenTelemetry | 不引入 | 无服务端和上传需求；保持小依赖，但不能直接复用 OTLP 分析管线 |
| Perfetto native protobuf | 不作为 canonical 格式 | 时钟/复杂轨道能力更强，但增加 SDK、转换和 schema 成本；JSON 在本次规模足够 |
| Tracy / `console-subscriber` | 不嵌入 | 原生 viewer、连接或 `tokio_unstable` 不适合用户离线报告；丢失实时调度/锁分析 |
| CrabNebula DevTools | 不作为产品依赖 | 外部托管 UI 与日志初始化不符合本地闭合采集路径；Tauri 开发体验需自己补齐 |
| Instruments / Safari Inspector / samply | 保留给开发者二次调查 | 能深入 CPU/布局；默认报告不含这些 profile，Worker attach 也仍须验证 |

canonical `records.ndjson` 写固定版本、闭合阶段、duration、计数、关联编号、缺失/截断原因；不是任意应用日志。
`trace.json` 使用 `X` 阶段、`i` 瞬时、`C` 计数、flow 关联，单位微秒；量化信息保留在 args，PID/TID 皆为合成编号。
同一线程的同步嵌套阶段用原线程轨道；跨 await/重叠的 attempt 用有界独立逻辑轨道，绝不伪造线程忙碌时间。
逻辑轨道最多 64 条，溢出事件留在 canonical records 并注明未投影；异步 duration 不相加计算 CPU。
JSON trace 对重叠非嵌套区间的处理有限，这是显式拆轨的理由与代价。[Perfetto 格式说明](https://perfetto.dev/docs/getting-started/other-formats)

## 5. 三条链路测点

所有行默认允许：闭合 `stage/outcome/safeCode`、报告内编号、本地时间；没有表列出的额外属性就不允许携带。
状态中的“已有”是复用现行能力；“新增”是本文建议。安全计数为有限非负整数，溢出标 `saturated`，不静默绕回。
结果行数、schema 大小和 capture 字节可泄露数据形状：native 内部可精确测，公开导出统一按二进制量级 bucket；阶段耗时保留。

### 5.1 打开文件

| 测点与定义 | realm | 已有/新增 | 额外允许属性 |
| --- | --- | --- | --- |
| 用户选择后 intent→Opening reducer；Open Latest 单列 | WebContent | 新增；已有 Open Latest feedback 探针 | 固定 action enum；不含菜单标题或路径 |
| 原生 picker 打开→返回；单列人工等待，不计 Open 性能 | Host | 新增 | `selected/canceled`，不含选择结果 |
| admission→accepted：含 availability/startup/prepare | Host | 已有 `nativeDispatch` | 固定 operation、冷/暖 epoch enum |
| spawn→Hello admitted；复用已热 Worker 标 notApplicable | Host | 新增 | build-match bool、固定 failure enum |
| 打开授权 descriptor→成功交付；不做第二次 source read | Host | 新增 | 本地/远程 enum、descriptor 数量 bucket |
| adapter Open→返回；finalize 单列 | Worker | 已有 execute/finalize | 已有 payload bytes bucket |
| capture 读取/结构解析/Document 构建，粗粒度各一次 | Worker | 新增 | 完成 Row Group 数、读取字节、coverage enum；计数 bucket |
| dispatch→first reading/terminal；loading commit/帧机会 | WebContent | 已有 | Job 事件数、可见性 enum |
| fetch→一帧返回；JSON 解析/插件解码各自测 | WebContent/Host | 已有 coarse slice；新增分拆 | 固定 frame-kind、帧字节 bucket |
| Document validator/一致性检查/冻结→发布 | WebContent | 新增；已有 statePublish 总阶段 | 固定 validator enum、block 数 bucket |
| 同一 Open attempt 起点→真实 File commit / 第二次可见 rAF，两项各自起算 | WebContent | 已有 renderCommit/firstFrameOpportunity | 固定 expired reason；不含 Document/Session 内容 |

Open 端到端起点是原生选择完成或 Open Latest intent，终点是内容的帧机会；二者起点不同，不混在一个分位数。
capture 只用已有 completed-unit 回调与粗 scope，不给 Page/row 热循环逐项埋点；不能改变 `check_live` 或 drain。
远程读取只记录操作类型与计数，网络阶段缺测就写 unavailable，不导出 endpoint/bucket/key，也不扩大产品远程承诺。

### 5.2 Query

| 测点与定义 | realm | 已有/新增 | 额外允许属性 |
| --- | --- | --- | --- |
| Query intent→loading commit/帧机会 | WebContent | 已有 | 固定 action/expired reason |
| native admission、冷启动分别显示；Worker received→取得执行/预留容量单列 | Host/Worker | 已有 dispatch 总段；新增 Worker queue scope | capacity disposition enum；不含 SQL 或 Session handle |
| logical planning/physical planning/exact-plan execute | Worker | 新增；已有 adapter execute 总段 | `phase` enum、batch 数 bucket |
| exact executed plan 的 metrics 完成收集 | Worker | 已有产品 Profile；新增耗时观测 | 固定 metric family 汇总；不含算子字符串、表达式、列名 |
| Arrow IPC 编码、header 编码、finalize | Worker | 新增细分；已有 finalize 总段 | batch/字节 bucket、固定 frame-kind |
| lane 计数→结果 reassembly→frame 返回前 | Host | 已有 lane/nativeFetch；新增组帧分拆 | process lane 累计/差值；不声称 per-Job wire bytes |
| invoke 返回→外层 envelope parse/ajv→header parse/ajv | WebContent | 新增细分；已有 resultBridge 总段 | 固定 schema enum、header 字节 bucket |
| `tableFromIPC`→跨字段 coherence→freeze | WebContent | 新增细分；已有 pluginDecode 总段 | row/column/batch 数 bucket；不含字段名/值 |
| claim/ack→Run reducer admission | WebContent/Host | 已有 ack/statePublish | disposition enum、ack 调用数 |
| 真正可见的结果网格 commit→帧机会；Summary 单列 | WebContent | 已有 Summary probe；新增网格 probe | 固定 surface enum、可见行/列数 bucket |
| 同一 cancel intent→control ack / terminal drain / feedback commit与帧机会，分支并列 | 各自 realm | 已有，保留四段语义，无先后保证且不相加 | fixed canceled/tooLate/failed；不含 error text |

`QueryResult.durationMs` 保持终态观察的原定义；新增“用户等待”从 intent 到结果帧机会，不能覆盖旧字段。
metrics 必须来自 exact executed physical-plan Arc；诊断不重建 plan，也不把 Profile 文本或名称直接打包。
帧返回与 validator 间没有屏幕可见性承诺；二次 rAF 也只表示帧机会。fetch/验证/解码/提交不可算进 Worker engine time。

### 5.3 UI、滚动与交互

| 测点与定义 | realm | 已有/新增 | 额外允许属性 |
| --- | --- | --- | --- |
| 可见 rAF interval 的 histogram/max；不逐帧导出 | WebContent | 已有 Job 期 max；新增可见监测与滚动期 histogram | callback 数、hidden 时长、interval bucket |
| wheel/scroll 手势→网格 viewport 更新→下一帧机会 | WebContent | 新增，每个手势最多一个汇总 | 固定 grid enum、更新次数、可见/overscan 数 bucket；无 offset |
| Tab/Tool/Document route、执行/取消等已注册 action handler 耗时 | WebContent | 新增 | 固定 action enum；不采全局键盘、按钮文本或输入 |
| handler 入口→反馈 commit→帧机会 | WebContent | 新增/复用 render probe | fixed presented/superseded/hidden/expired |
| `<Profiler onRender>`：render actual/base 与 commitTime | WebContent | 新增，限 profiling/dev 构建 | 5 个固定区域 enum、mount/update phase；无动态 component ID |
| Editor 的 owner→projection 收到→Editor commit | 两个 WebContent realm | 已有移动 User Timing；新增提交关联 | presentation 编号、projection generation；无 Tab 标题 |
| 每秒一次诊断 HUD 刷新成本 | WebContent | 新增，单独归 `diagnostics` | HUD render duration、记录吞吐、dropped |

手势起止按首个已处理 scroll 事件和 150 ms 静默窗口定义，最长 5 秒；最多同时 4 个手势。handler 计时测不到主线程开始处理之前的排队。
Event Timing 只 feature-detect 后作为额外轨道；最低 macOS 26.0 不保证支持。无 API 时写 unavailable，不能替代为伪 INP。
不依赖 WKWebView 缺失的 `longtask / long-animation-frame / layout-shift`；rAF 大间隔不能直接叫作 Long Task 或掉帧数。
刷新周期先在可见 idle 窗口估计，仅报间隔分布；120 Hz/60 Hz 分开。后台、最小化和 sleep 的 gap 从卡顿统计排除。
Profiler 的 `actualDuration` 是 React render scope 的 elapsed 耗时，不是线程 CPU 时间或 commit duration；常规 production 不回调，报告明确 `reactRenderDuration=unavailable`。[React 文档](https://react.dev/reference/react/Profiler)
layout effect 的观测保留 StrictMode 去重及 10 秒 probe 过期；固定 5 区域为 Workbench、Document、ResultGrid、Tools、EditorProjection。
机会：Summary 提交不等于 Rows Grid 可见；给真正激活的 surface 加探针，未切到 Rows 的 Query 不声称网格已显示。

## 6. 监测、采集、导出与汇报 UX

### 6.1 开发时持续监测

拟新增 `Help ▸ Diagnostics ▸ Start Performance Monitor`，对应 Command Center action；菜单/文案进入 typed i18n catalog。
`bun run dev` 仍默认关闭；拟新增 `PRISENA_PERF_MODE=watch bun run dev` 仅本次进程生效，兼容入口提示旧 V1 开关应单独关闭。
命令尚未实现；启动参数不会写入 settings，不延伸到下一次启动，不改变 Job 资源政策。
HUD 每秒一次显示：最近 30 秒 frame gap 分布、最近 Open/Query 阶段、Host/Worker CPU 与 footprint、采样覆盖和丢弃数。
HUD 可关闭；状态条仍有“监测中”。展开面板显示最近 20 个 attempt 的阶段表与 sample count，不堆完整事件列表。
达到软吞吐阈值时合并 UI counters；不降低业务 frame/Query 的优先级。看不见的窗口停 rAF，后台状态不是“流畅”。
“录制此问题”从清空后的新窗口开始；Watching 只帮助定位复现动作，不会自动捕获或保存问题。

### 6.2 用户手动录制

1. 原生 Help 菜单启动，说明“仅记录性能与计数，不含路径、SQL、数据或错误；不会上传”；默认 30 秒，可选 60/120 秒。
2. 显示录制范围“当前 Workspace 与其 Editor Windows”，显示倒计时和停止按钮；共享 Worker 资源指标单列提醒。
3. 用户复现；截止或手动停止进入 `Stopping`，记录 Host cutoff、发 Stop；Query/Open 继续。诊断收尾最多等 1 秒，未应答 realm 标 missing，再进入 Frozen。
4. 预览阶段摘要、覆盖、丢弃与未知指标；异常结束仍允许导出部分记录，不能显示“全部采集成功”。
5. 点击导出打开 native `NSSavePanel`；WebView 只传意图与短 capture token，不提供文件路径。取消保存保留 Frozen。

Stopping 保留 capture generation，停止产生新事件，只收截止前已有事件的 final batch；无法确认其在 cutoff 前的跨界记录标 uncertain/partial，不纳入完整阶段统计。
到收尾期限再拒收该 generation 的晚到记录/校准；realm 退出可能丢失全部未提交及在途记录，报告标 missing，无法确定损失量时标 unknown。收尾只等待诊断，不等待或影响 Job。
每秒最多提交一次、每 batch 最多 256 records/64 KiB、每 realm 最多一个在途 batch；桥阻塞则本地覆盖，不能建立重试洪泛。
超过 8 个 presentation realm 只取当前活动者与其 owner，其他标 omitted；界面可见地显示这一上限。

### 6.3 包内容与脱敏级别

导出为新建 `*.prisena-perf/` 目录；不覆盖现有目录，不跟随目标子项 symlink。native 保留目标父目录句柄，临时写完后原子发布。
包内固定四个文件；无需 zip 依赖，用户可用 Finder 的 Compress 后手工附 issue。代价是比直接 ZIP 多一步。

| 文件 | 内容与界限 |
| --- | --- |
| `manifest.json` | schema/build/git/toolchain/OS/app/profile 模式、相对时长、realm 覆盖、预算、时钟 uncertainty、缺失与截断；不含用户名、PID、机器 ID、日历时间 |
| `report.md` | 三链路摘要表、样本量、最大值与 median/p95、测点定义、缺口、复现模板；少于 20 样本时 p95 显示样本不足 |
| `records.ndjson` | canonical typed records，身份稠密重映射、数据形状 bucket；最大 8 MiB |
| `trace.json` | 标准事件投影、合成轨道、flow 与测量不确定性；最大 8 MiB，包合计硬上限 16 MiB |

只有一种可共享级别：**data-free**。开发者在本机面板可看精确资源计数，但公共包只含数值 bucket，不提供“完整数据”开关。
不给 SQL/路径做 hash；即使 hash 也能被字典反推。无 Plan 文本、截图、SQL 编辑内容、完整配置、崩溃堆栈、常规 stderr/log。
性能、shape bucket 与 build 信息仍可能间接暴露工作负载，不把 data-free 说成匿名保证；预览列出字段类型供用户判断。
导出总量不足以容纳时保留 manifest/report，按明确优先级保留业务阶段、丢弃 UI counters，注明未投影/丢弃数量。
导出在 blocking writer 中进行，冻结内存限额内流式转换，不把两个完整 JSON 副本回传 WebView，不收集其他文件作附件。

汇报：用户复制模板、描述复现和体感，检查自由文本后自己在 `prisena/prisena` 新建/补充 Performance Issue、手动附压缩包。
应用不创建 issue、不上传、不打开带诊断数据的 URL；GitHub 工具只供后续经明确授权的开发者流程，遵循 [issue-tracker](../agents/issue-tracker.md)。
模板注明公开 issue 不附私有源数据；安全漏洞按 SECURITY.md 的现有私下汇报渠道处理，不经性能 issue 披露。
接收开发者先核对 schema/build、完整性、构建模式，再读阶段表、离线 trace；必要时请求脱敏的最小复现，不能从包还原源。

## 7. 预算、验证和安全

下表是实施前的**候选门禁**，不是已测值，也不是 release SLA；先用实测校准，超限就减少测点或停止该 collector。

| 模式/维度 | 初始预算 | 验证办法与失败处理 |
| --- | --- | --- |
| Off | 不读诊断时钟、不运行 rAF/资源 timer、不留记录、不写盘 | spy/counter 单测 + native 对比；允许冷通道句柄固定成本，量化后公示 |
| Watching | 业务 wall time median 增量 ≤2%；可见 idle CPU 增量 ≤1 个百分点 | 同构建 Off/Watch 随机交替；不足量化精度报告无法判定 |
| Recording | Open/Query median 增量 ≤5%；p95 增量 ≤10% | 固定源/SQL 本地执行但不进报告；超限 collector 降级，不改业务语义 |
| UI handler | 100 次 aggregate/enqueue 总耗时 ≤20 ms（摊销 ≤0.2 ms）；每秒刷新一次 | native WKWebView 1 ms 量化下批量计时 + Inspector 抽查，不声称单次 sub-ms p95 |
| 内存 | producer 各 1 MiB/4,096 records，最多 8 Web realm/4 Worker；全局存储配额 32 MiB 含 producer/freeze/map/queue/writer workspace | native 按实际 allocation 计费，Web 按闭合 slot + 编码配额约束并实测 heap/footprint；32 MiB 不是 JS heap 或总进程内存承诺 |
| 速率 | Worker ≤200 records/s；Web 按 batch 上限；全局 ≤2,000 records/s | 超限合并 counters、丢弃并报告；独立接收任务不饥饿业务 |
| 时间/磁盘 | 用户采集 ≤120 s；Frozen ≤10 min；只显式导出、包 ≤16 MiB | fake clock + native save cancel/磁盘满/权限拒绝；Job 结果保持一致 |

用同一 compiled build、同一 disposable fixture 做 Off/Watch/Record 三组，每组至少 30 次，冷热 Worker 分开、顺序随机。
Query 用同一 SQL，区分 engine time、用户等待、decode/ajv、commit；Open 区分 picker 人工等待与自动链路，记录缓存状态。
UI 用大 Arrow 网格、Raw plan 虚拟化、Document 滚动、Tab/Tool 切换与 Editor 移动；检查最小窗口、light/dark/system、60/120 Hz。
production 与 profiling build 分开报告；StrictMode、Inspector、Profiler、HUD 本身都是扰动项，不能拿不同构建直接 A/B。
验证范围含 baseline 的 native 工作流：[LOCAL_ACCEPTANCE.md](../LOCAL_ACCEPTANCE.md)；Browser Mock 只验证呈现，不证明 backend 集成。
至少覆盖 disabled fast-path、schema 拒绝、sequence 去重、映射过期、计数饱和、时钟异常、stop race、ring/drop 与输出截断。
故障注入包括 Worker 无通道/满 socket/断连/畸形 flood、WebView 卡死、owner 关闭、sleep/wake、保存拒绝；比较 Job 终态和真实结果。
privacy 测试用唯一 sentinel 植入路径/SQL/值/错误/凭据，扫描所有导出字节；同时测试未知字段拒绝，不能把字符串扫描当成唯一安全证明。

| SECURITY.md 底线 | B 的对应控制与剩余限制 |
| --- | --- |
| 凭据不入日志/诊断 | 无任意文本字段、无 Debug/Display payload；collector 不接 credential 或 raw error |
| Worker 只读授权 descriptor、受 Seatbelt 限制 | 诊断 FD 不承载 descriptor/路径，Host 本地导出；无 sandbox 扩权，native 验证继承通信 |
| owner/Editor 权限保持 | owner 代转、native 校验目录；child 无保存或源 authority；原有 Tauri capabilities 不变 |
| 诊断不能影响 Job | 只观察、无等待、失败关闭诊断端点；不 fence Job channel，不改结果 bounds/cancel/lease |
| 无遥测/无上传 | 无新网络代码、服务器/在线 UI、自动 issue；Inspector/独立工具只由开发者另行开启 |
| 证据真实且有界 | 记录来源/定义/误差/缺失；metrics 不重建计划；报告不会声称释放内存或屏幕已呈现 |

相关 owning docs 在实现 PR 同步更新；本文设计阶段不改变 SECURITY.md、现行 API、Tauri permission、Job/Session/Run 或产品范围。

## 8. 实施：每阶段一个 PR

| 阶段 | 用户得到的结果 | 完成条件 |
| --- | --- | --- |
| B0：契约与测试底座 | 可审阅的字段/预算/隐私与生命周期契约 | ADR 接受；Rust schema/generated wire、掉包/拒绝/时钟模型单测；无 UI 承诺提前落地 |
| B1：已有链路可录制 | 原生菜单启停，已有 V1 + Worker timing 本地预览/导出 | 不新增 Worker 通道；数据无泄露、导出失败隔离、批次有界；frontend/Rust/wire/native 全检 |
| B2：UI 与桥开销可分辨 | HUD、ajv/Arrow/发布分拆，实际 Grid/Editor/交互/滚动探针 | WKWebView native 与最小窗口/主题 smoke；Off/Watch/Record 预算过关；生产 React render 耗时标 unavailable |
| B3：Worker 深层阶段 | 独立诊断 FD，planning/execute/encode 与 capture 阶段 | Seatbelt、热 Worker 中途录制、共享进程/epoch/drop/故障隔离 native 测；Host graph 不引入引擎 |
| B4：可汇报的稳定包 | 摘要规则、离线 trace 指南、issue 模板和 profiling 开发入口 | 包体上限/无覆盖/磁盘失败、sentinel、安全审查；完整三链路 native acceptance 与开销基线 |

每个 PR 都独立可用并声明未实现字段；不可为接上深层轨道而阻塞 B1 的用户导出，也不可将 B3 缺失显示成零。
涉及 frontend 时按仓库运行 build/visual smoke；涉及 Rust 时 fmt/unit/clippy；跨 stack 和新 bridge 时全部 gates + native workflow。
协议实现不改现有 protobuf，故不触发其描述符生成；若实施改用 Job/gRPC，必须重新讨论契约及钉定 protoc，不能当等价细节处理。
需要两项 ADR：①安全字段、native 采集/导出 authority、继承 FD 和跨 realm schema；②只有引入 profiling build/dependency pin 时的构建/依赖决策。
HUD 布局、文案和图表不写 ADR，进入 CHANGELOG 与 owning docs；不在本文预占 ADR 编号。
拟新增模式、命令、包 schema 和界限分别同步 BUILD、ARCHITECTURE、PLUGINS、SECURITY、PRODUCT_MAP；无 release SLA 新承诺。

需所有者决定：是否接受维护窄 recorder 与一个新私有 FD 的成本；先做 B1–B2 还是连 B3 一起投入。
另需确认：手动录制是否进入普通产品构建；30 秒默认/120 秒上限、公开包 shape bucket、目录导出多一步压缩是否合适。
profiler 开发入口若批准，使用显式独立 build selection，不在普通 app 开启 macOS devtools/private API，也不把其耗时混入正常构建基线。

## 9. 容易被漏掉的风险与机会

- **IPC 最后一段仍是盲区**：Host 回应准备结束至 WebView invoke resolve 包含调度、IPC 编码/复制，不能做差后标 serialization CPU；二次调查用 Instruments。
- **ajv 与 freeze 可能比 JSON.parse 更贵**：单独测 header/envelope validator、跨字段 coherence 和冻结；不为降低数字绕过校验。
- **共享 lane/Worker 的归因**：多 Workspace、后台 child read 与 Query 同时发生；只有 Job 内 scope 可精确关联，进程 CPU/lane 只是上下文。
- **冷 Open 没有 epoch**：保留 attempt-only 阶段，等 admission 后补映射；不能给历史记录伪造提前存在的 epoch。
- **Editor 延迟不全在 React**：owner projection 构造、same-origin bridge、Editor realm 排队各可能卡；两侧独立 commit，不给 child 新 authority。
- **观察者本身排队**：主线程卡住时 collector/flush/校准也迟到；必须显示缺失与 uncertainty，停止按钮由 native 计时兜底。
- **内存与数据 shape**：Worker retained bytes 不是 footprint，WebContent 不可测不是零；细粒度 byte/row 计数仍有隐私价值，公开包降精度。
- **诊断通道成为 DoS 面**：被攻陷的 Worker 可洪泛；限包、限速、固定解析预算、关闭诊断 socket，不让 collector 拖慢控制 lane。
- **时间线不是 CPU profile**：并行算子、跨 await 的 wall time 不能简单相加；B 的包定位责任段，再由离线 native profiler 追代码热点。

## 10. 资料与核查边界

仓库依据：[V1 诊断](plugin-performance-diagnostics-v1.md)、[现行 plugin/Jobs](../PLUGINS.md)、[架构](../ARCHITECTURE.md)、[安全](../../SECURITY.md)、[ADR 规则](../agents/domain.md)。
测点落点：[pluginPerformance.ts](../../src/api/pluginPerformance.ts)、[formatOperation.ts](../../src/api/formatOperation.ts)、[tabularPayload.ts](../../src/api/tabularPayload.ts)、[wire.ts](../../src/api/wire.ts)。
原生边界：[supervision.rs](../../crates/prisena-format-plugin-host/src/supervision.rs)、[sandbox.rs](../../crates/prisena-format-worker-runtime/src/sandbox.rs)、[host.rs](../../src-tauri/src/host.rs)、[editorWindows.ts](../../src/editorWindows.ts)。
外部格式与渲染定义补核于 2026-10-05：[Perfetto external formats](https://perfetto.dev/docs/getting-started/other-formats)、[React Profiler](https://react.dev/reference/react/Profiler)。
WebKit 特性、版本和第三方工具取 Lead 的已核实清单；客户端流程补读上表第一方资料。本文没有运行 app 或验证 Seatbelt 诊断 FD，也没有把建议宣称为实现。

## 11. 与 A 的主要分歧

初稿完成后阅读 [方案 A](observability-design-20261005.md)。以下按 A 当前文本比较；B 主体保持独立选择，所有取舍均为建议。

| 分歧点（A 的选择） | B 的选择 | 理由 | 代价 |
| --- | --- | --- | --- |
| Rust `tracing` + 自写 Layer；前端 User Timing 为门面 | typed facade，User Timing 仅可选镜像 | 字段能力从 producer 即闭合，避免框架/第三方自动文本；保持小依赖 | 少了生态 span，维护独立 schema/collector |
| 一个 Chrome JSON 作为采集模型 | canonical typed records + Chrome JSON 投影 | 保存原始 realm 定义、partial/误差、无法画出的事件，不让 viewer 决定证据含义 | 包内部分重复，必须共享总量预算 |
| Worker 定期经控制 lane/JobSnapshot 诊断字段上报 | 先用已有 timing，深层新增独立继承 datagram | 不让高频观测竞争控制 lane，不改 Job protobuf | 多一个 FD/私有契约，Seatbelt/白名单验收成本 |
| L0/L1/L2，后两级可含 SQL、文件名、计划和路径 | 仅 data-free；公开 shape bucket，不含这些文本或 hash | 本任务已定底线要求无路径/SQL/值/原始错误，录制不能扩张成数据汇报通道 | 报告无法重现 SQL/源，深挖需另给最小复现 |
| 10 分钟录制、20k/50k 事件环、ZIP 含设置/日志 | 默认 30 秒、最多 120 秒；slot/byte 双界；四文件目录，无常规日志/配置 | 聚焦复现窗口、便于审核容量，不新增压缩依赖 | 长场景只得 partial，用户需手动压缩目录 |
| WebContent footprint 近似归属、长任务/交互近似 | WebContent memory unavailable；只报 frame gap 与已处理 action，不称 Long Task/INP | 避免把进程猜测和排队近似当正式产品证据 | 少一条资源轨和 API 缺失时的完整输入延迟 |
| 开发态 Tauri tracing、迁移 eprintln、保留 V1 stderr 投影 | 不开自动框架 span，不扩常规日志，V1/新 recorder 互斥 | 性能任务范围更窄，先验证数据安全与采集开销 | IPC 框架内部仍需 Inspector/Instruments 二次调查 |
| 核心/Worker 完成后接用户采集 UX | B1 先交付已有阶段的本地录制导出，B3 才深挖 Worker | 早形成可用的汇报闭环，未实现轨道清楚标缺测 | 早期报告深度有限；后期要迁移 collector |

另有共享方向：默认关闭、有界、Host 原生保存、离线查看、生成 wire、exact-plan metrics、production Profiler 缺测、无上传与无 release SLA。
A 中 L1/L2 与本任务已定“无数据”存在冲突；若所有者选 A，也须先删去这些级别，不能视为实现时可自由放开的细节。
