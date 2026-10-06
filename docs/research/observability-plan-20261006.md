# 可观测性实施计划，2026-10-06

仓库所有者在 2026-10-06 读完[方案对比](observability-design-comparison-20261005.md)后要求“全部按照建议的方案开始做”。
本文是执行台账：记录基线、原则、各阶段范围、完成条件与状态；它不是原生验收记录。
设计依据是对比文档 §6 的综合方案；[方案 A](observability-design-20261005.md)、[方案 B](observability-design-b-20261005.md)
与两份审查（[A](observability-design-review-20261005.md)、[B](observability-design-b-review-20261005.md)）保留为设计输入，不再改写。

## 基线与协作

- 基线：`fe53be59`（#596）。
- 每个阶段一个 PR，分支名 `claude/observability-<阶段>`；由 Orca Worker 实现，draft PR 经 Lead 复核后由 Lead squash 合入 `main`
  （所有者 2026-10-06 确认，沿用插件平台计划的授权）。
- 本阶段开始时在台账补充设计说明，合入后回填 PR 与提交。

## 原则

- 六条底线不变：诊断默认关闭；有界；无数据（不含源路径、文件名、SQL、值、原始错误）；诊断失败不改变任何 Job 结果；不新增 Tauri 权限、WebView 不提供文件路径；无遥测、无上传。
- 不引入 `tracing-subscriber`；在 V1 闭合枚举上扩展类型化记录。`tauri/tracing` 只做显式实验构建，永不用于验收与基线。
- 导出包严格 data-free：身份在离开 Host 内存前重映射为稠密序号，时间相对化，无 PID、窗口标签、日历时间与自由文本日志。
- 不新增 CI、pre-push hook 或 integration-test target；需要真实进程的测试默认 `#[ignore]`，由文档给出命令。
- 只有不可逆的跨进程契约、导出 authority 与产品范围才写 ADR，且 ADR 随首个实现 PR 落地。
- 每个 PR 写明是否做了原生 GUI（WKWebView）验收；Browser Mock 不能代替。
- 加法式 proto 改动按常规流程：改 `format_worker.proto`、用 protoc 33.4 重生成 `EXPECTED_DESCRIPTOR_SHA256`、把最宽值放进 `the_widest_result_snapshot_fits_one_control_message` 夹具。

## 阶段

| 阶段 | 范围 | 完成条件 | 状态 |
| --- | --- | --- | --- |
| 0 | 设计记录与本台账 | 五份设计文档与本文进入 `docs/research/` | 已合入 [#597](https://github.com/prisena/prisena/pull/597)，`543ab2ee` |
| 1a | Worker 定长分段计时 | `WorkerJobTiming` 新增 Open（源附着、读取、元数据解码、结构捕获、Document 构造）与 Query（排队等待、规划、执行、编码、指标收集）的 `optional uint64` 字段；SDK 提供闭合的阶段上报接口；Parquet Open 与共享 Query 执行器上报；Host 以新的 `PluginPerformanceStage` 变体写 V1 stderr；最宽快照夹具与描述符摘要更新；spawned Worker 的 ignored 测试断言字段存在；不新增通道、命令或设置 | 已合入 [#598](https://github.com/prisena/prisena/pull/598)，`e6fcd012`；最宽控制消息余量 2,276 B；真实 Worker 探针 Open 五段与 Query 五段均非零；未做原生 GUI 验收 |
| 1b | 开发态状态栏与帧直方图 | Job Channel 终态事件携带有界的 `workerTiming`；Vite define 控制的开发态状态栏一行（最近一次 Open/Query/Preview 的分段与最近一秒帧统计，按窗口）；全关开关；rAF 只在可见且开启时运行；V1 记录与 stderr 行为不变；无新命令、无持久化、无 HUD 覆盖层 | 已合入 [#599](https://github.com/prisena/prisena/pull/599)，`518ab453`；原生 GUI 已于 2026-10-07 验收 |
| 2 | 录制与导出（安全边界，ADR ①） | V1 闭合枚举扩出带起点、窗口序号的类型化记录；三处启动期开关改为运行时开关；录制状态机（默认 60 秒，可延长到本次录制内开始的 Job 结束 ≤ 10 分钟，Watching 保存最近 30 秒，都经预览）；WebView 段用生成的类型化请求提交；Host 合并、按来源配额与速率；身份重映射与时间相对化；`NSSavePanel` 导出单个 `.json`（`traceEvents` + `prisena` 键）；“复制摘要”；哨兵扫描测试；`SECURITY.md` 隐私条目与“畸形诊断关闭端点、不 fence”的裁决；release 入口按所有者决定 | 已合入 [#601](https://github.com/prisena/prisena/pull/601)，`f5743d8b`（ADR-0170）；普通构建提供录制、导出与“保存最近 30 秒”，导出仅经 NSSavePanel；原生 GUI 已于 2026-10-07 验收 |
| 3 | WebView 仪表（无新命令） | 外层 envelope parse/ajv；拆 `pluginDecode`（校验 / 模型构造）；tabular header 与 Arrow 解码；网格首次可见与滚动手势汇总；Event Timing（`type` 形式）与 `event.timeStamp` 回退；主线程延迟下界；resize/focus/遮挡瞬时事件；Editor Window 投影提交；`retained*` 作内存代理；环境字段；profiling 构建下的 `<Profiler>` 五区域 | 3a 已合入 [#600](https://github.com/prisena/prisena/pull/600)，`7460a3e8`；3b 已合入 [#602](https://github.com/prisena/prisena/pull/602)，`b7a77495`；原生 GUI 已于 2026-10-07 验收 |
| 4 | 独立诊断通道（证据驱动，ADR ②） | 双向继承 datagram FD（包 ≤ 2 KiB、显式 socket 缓冲、序号与丢弃计数、限速、专用阻塞接收线程、Off 时不读、收到 `SCM_RIGHTS` 即关闭端点）；Worker 进行中阶段与 partial；冷启动分解；沿用阶段 2 已实现的 owner WebView↔Host 经 `invoke` 四时间戳校准；排队原因、可记账的内存峰值与 spill（区分 Worker 与单 Query 归属）；先做 Seatbelt 下发送的原生验证 | 已合入 [#603](https://github.com/prisena/prisena/pull/603)，`e6c3ecde`（ADR-0171）；含 Lead 复核修复的发送路径丢失（`b5947c95`）；原生 GUI 已于 2026-10-07 验收 |
| 5 | 分析与基线 | `scripts/perf/` 摘要与对照脚本；关闭态微基准、热 Query 同二进制 A/B、冷 Open 探针；V1 stderr 的终态；owning docs 同步 | 已合入 [#604](https://github.com/prisena/prisena/pull/604)，`d64e098e`；证据在修复后的 `e2ae3f2d` 上重测，见 `evidence/observability-p5-20261006-fixed/`；原生 GUI 已于 2026-10-07 验收 |
| 可选 | 实验 | `tauri/tracing` 实验构建、Instruments signpost、`samply` 对 Seatbelt Worker 的可行性 | 未排期 |

## 所有者已确认的决定

2026-10-06 继续实施时，所有者明确选择：

1. 普通产品构建提供手动录制、导出，以及主动开启 Watching 后“保存最近 30 秒”的全部入口；默认关闭、无上传、本机保存。
2. 结构与传输计数精确，仅对数据基数分桶（`structuralExact`）。
3. 各阶段仍由 Lead 复核后直接 squash 合入 `main`，无需逐 PR 再次确认。

## 2026-10-06 历史接续核对

以下条目按发生顺序保存当时状态；当前状态以顶部阶段表为准。早期本地复核和共享 target 的旧门禁，不能替代当前固定源码/私有 target 的复验。

- 阶段 1b 的 [#599](https://github.com/prisena/prisena/pull/599) 已整理到 `main` 基线，完成十项阶段字段的有界转发；提交 `0caf0864`。Worker 报告自动化门禁和 Browser Mock 视觉检查通过。原生桌面锁定，WKWebView 验收仍未完成，不能用 spawned Worker 测试代替。
- 阶段 3a 的 [#600](https://github.com/prisena/prisena/pull/600) 已修正首次网格探针结束后反复检查布局、稳定同网格/同启用周期的滚动上下文；`6a81fb20`，叠放 #599，自动门禁与 15 项浏览器探针通过；原生 GUI pending。
- 阶段 2 已实现闭合记录与运行时三开关、完整阶段分类、Host 有界状态机/配额/身份/四时间戳、生成 WebView 段、预览/原生单 JSON/复制摘要及普通构建全入口；两份草案已按 R1+W / structuralExact 收敛并纳入提交 `7d26b550`，draft [#601](https://github.com/prisena/prisena/pull/601)。晚到运行时复核由 `777138b2` 闭合：普通/DEV 上下文共用不可复用的启用周期 token，Off/换代立即撤销手势、Job 帧与所有旧 render probe 的 rAF/定时器，无须再滚动/回调，无读时钟/写日志/flush；旧 expiry 不能消费新同 key probe，状态/代际未变则保留聚合。Bun 1,526 / Rust workspace 703 项测试、fmt/clippy、82 份生成契约、构建/选择/边界门禁与 4 项真实 spawned Worker 检查通过；此纯前端跟进重跑 Bun/构建/生成/五种选择，未改 Rust，其既有门禁证据保持。浏览器预览 10 项与网格 19 项（DEV 与 nonDEV）检查、light/dark 最小窗口通过。详见[验证记录](observability-phase2-verification-20261006.md)。Lead 复核及原生 GUI pending，不能声称总体完成。
- 阶段 3b 实现提交 `6867fa02`、draft [#602](https://github.com/prisena/prisena/pull/602)，已实现 Event Timing/独立 handler fallback、10 Hz 主线程延迟下界、窗口/刷新事实、Editor 实际投影 commit、环境及显式 profiling 构建五区域，沿用 #601 四时间戳/目录 authority 与运行时关闭周期；生产 normal/profiling 浏览器夹具各 13 项通过，light/dark/system 最小窗口复核通过。Bun 1,543 / Rust workspace 706 项测试、fmt/clippy、83 份生成契约、普通/profiling 构建、六种选择与 Host/Worker 门禁、9 项 opt-in 原生 V1 单测和 4 项真实 spawned 检查通过；两轴复核无剩余 blocker。完整验证见[验证记录](observability-phase3b-verification-20261006.md)。原生 GUI pending，不能声称全部可观测性完成。
- 阶段 4、5 尚未实现。对比文档 §6 中的排队原因、可记账的内存峰值与 spill 未在原台账写全，随阶段 4 补齐；须区分 Worker 级和单 Query 级，无法归属时明确缺测。
- 当前 Worker 固定终态计时始终采集，Host/WebView 的关闭不等于 Worker 零计时开销。阶段 4 明确运行时门禁范围，阶段 5 测量实际关闭态成本。
- 阶段 4 的新复核边界：可考虑可选 FD 202，但独立诊断不能复用 descriptor lane（现 send 可等待 2 秒且容忍坏包，不同于诊断 try-send/坏包关闭）；Off 不读准确指 Host 诊断接收端，Worker 控制端仍须接 Begin/Stop。此条为阶段4实现前置边界；当前实现与证据见阶段4契约和验证记录。
- 可选 tracing/signpost/samply 实验不属于必选完成条件。

- 阶段 2 的早期“复核 clean”证据已被 Lead 在 `3fe73598` 复现的五项有效阻塞推翻。修正代码 `dee21aed89e3c4b570a2a96fe0f98ecacf4cbafe`：native/JS 双侧精确目标及 Editor owner-realm callback、所有冻结模式与不可信数值时间、Host 拒收/真实本地丢失一次记账、Watching 固定截止点 1s 全 realm drain/唯一 nonce/缺席覆盖、probe checked 时间差及控制采样持锁。追加变量发送延迟、晚校准不改旧轴和真正损失重试语义回归。Bun 1,531 / Rust 713、完整门禁及 4 项真实 spawned 通过；跟进 Standards/Spec 无剩余阻塞，仅表示本地复核，Lead 独立复核及 native GUI 仍 pending。阶段 3b 在 #602 已实现，并已接入本次修正；阶段 4/5 仍未实现，不能宣称总体完成。

- 阶段 3b 合并固定代码 `7370576bf44b0ac5c6296b4b58a62917308d3a55` 接入 #601 修正 `dee21aed`，保留显式 native/JS 目标、snapshot nonce 与环境、每条记录原时钟轴和 512 行/256 KiB 预览。合并 Spec 再发现首次 Editor 投影可早于诊断启用，已在认证连接上先同步传递 owner 已缓存的生成状态；nonce/record subscription 先于启用与 probe，原业务交付/确认无等待，失败不抑制 didRender。单独 child log 首次 receive/commit、取消/重启、真正 nonce/初始记录保留回归通过，移除 seed 后回归失败。完整 Bun 1,550 / Rust 716、普通及 profiling 构建、83 份 wire、六种选择与 Host/Worker 门禁、9 项 opt-in 和 4 项真实 spawned 均通过；生产 normal/profiling 各 13 项、预览 light/dark/system 最小窗口 10 项、网格 19 项通过；跟进两轴复核 clean 仍不等于 Lead 批准或原生验收。原生 GUI pending；阶段 4/5 未实现，不宣称总体完成。

- 阶段4 draft [#603](https://github.com/prisena/prisena/pull/603)，实现 `1ccbbbe9`，保留阶段2五项修正和阶段3b提交。新增独立 FD202、真实scope/partial、队列原因、Query/Worker reservation峰值与 exact Arc spill；Rust workspace 737 / Bun 1550 / opt-in native V1 9 / 真实 spawned 6 项通过，生成契约、普通/profiling构建、六种选择及 Host/Worker 门禁通过，两轴复核无剩余 blocker。真实 Sort spill_count=3、bytes=294181416；light/dark/system 最小窗口检查通过（Browser Mock 非原生）。见[契约](observability-phase4-contract-20261006.md)与[验证](observability-phase4-verification-20261006.md)。待 Lead 独立复核，原生 GUI/phase5 pending，不声称整体完成。

- 阶段 3b 的 `ab8d25d1` 经 Lead 独立复核仍有三项 P2，旧本地 clean 证据不能替代该复核。
  本次独立修正保留 #601 五项修复：UI action 使用私有随机 incarnation，真实 owner/Editor/reload
  导出不同 ordinal，Editor projection 的有意共享关联保留；Event Timing 把未检查 entries 与已知
  dropped records 分开，实际 ordinary/DEV 上下文均按启用周期转发，Host 按 realm 累计高水位去重；
  导出显式保留 reportOmittedRows 与 summaryOmittedRows。540 groups 真实三段导出512行/28遗漏，
  720 groups 导出208遗漏。完整回归与门禁见[新增修复证据](observability-phase3b-verification-20261006.md#accuracy-review-repairs)。
  Lead 再复核与原生 GUI 仍 pending，不能宣称整体完成。

- 阶段3b三项准确性修复固定生产 SHA `2c3e95ca9b9d714dbd60eb26932fb34e4d448c05`：
  Bun1559 / Rust721 / opt-in native V1 9 / 真实 spawned4 全通过；fmt/clippy、83份wire、
  普通/profiling构建、六种选择、Host/完整Worker门禁与两轴复核通过。浏览器 light/dark/system
  的1080×700与960×640十项、normal WebView十三项通过，均不是原生GUI验收。
  #603同步该修复后独立再验证；phase5及原生收口仍待完成。

- #602三项准确性修复生产 `2c3e95ca` 已在 #603 的独立整合 `e094d980` 保留，
  docs-only `8edaf250` 纳入固定证据。14项manifest定义、Worker尾部覆盖、partial/resource/queue
  groups全部保留。新增521组混合最终JSON回归证明512行/9遗漏、资源max与partial保持、
  未伪造资源时长；48项聚焦Rust测试通过。整合门禁单独回填，phase5/原生GUI仍pending。

- #603 整合代码 `e094d980` 全部再验证通过：Rust743 / Bun1559 / opt-in native V1 9 /
  真实 spawned6（16.10秒，Sort spill_count3 / bytes294181416）。fmt/clippy、83份wire、
  普通及profiling构建、六种选择、registration/import/marks、Host/完整Worker门禁均通过；
  14项定义与Worker metadata保留，阶段4混合导出回归及两轴复核clean。light/dark/system
  的1080×700/960×640含system-dark共70项通过，10列资源与新覆盖文案无横向溢出。
  Lead独立复核、原生GUI/NSSavePanel以及phase5仍pending，不宣称全部完成。

- Lead 对 #603 的七项有效复核缺口已在独立修正 `685d00d6` 闭合，测试跟进
  `717be921` / `215cac47` 保留可审历史。默认 Off 跨代原子 park、真正 Worker X/C、
  native clock/error、独立 capture loss、无等待 loss/Ready handoff、真实 terminal Finalize
  与 close 事务 peak 已有语义回归。私有一致 target：Rust759 / Bun1559 / V1九项 /
  Seatbelt 六项及新增 Ready/目录锁隔离一项通过；fmt/clippy、83份wire、六种前端选择、
  Host/完整Worker/import/registration/marks通过。70项浏览器主题/最小窗口检查通过。
  早期共享 target 证据不能绑定固定 SHA；本次记录真实输入与二进制 hash，见阶段4验证。
  Lead 再复核、phase5与原生GUI仍 pending，不宣称整体完成。

- 阶段4真实冷 Open 基线在旧序列复现 Clock proof 到达后 End 超过 deferred Begin：
  受控单测先失败 `[End, Begin]`，`8acd716a` 改为同批先处理闭合控制再按原序处理记录，
  58项Host单测/Clippy通过并push #603；phase5已合入，最终冷录制partial为零。
- 阶段5 [#604](https://github.com/prisena/prisena/pull/604) 的代码与实际非GUI实验完成：
  固定测量源码 `6ad9125b`，同一私有target/opt3/normal/锁定依赖/编译输入与binary hash，
  每条件24测量样本、每block两次warmup，Off微基准+热Query+真正process-cold Open。
  Watching热Query及Recording/Watching冷Open覆盖合格；两次Recording热Query分别
  localOverflow2/4，保留两次完整样本且比较unavailable，不能宣称低开销。
  Rust762/Bun1598/86份wire、完整Host/Worker和生成/构建/选择门禁、V1十项、
  正式Seatbelt spawned六项与Ready锁隔离一项、浏览器70项通过。
  typed stderr兼容保留且默认关闭，实际768行/146688B独立I/O测量，未重复采Job指标。
  [原始证据与验证](observability-phase5-verification-20261006.md)保留所有数值/缺测/误差。
  可选Instruments/samply/tracing不是必选实现；仍须Lead复核/squash及用户解锁后的
  真正WKWebView/menu/Editor/NSSavePanel验收，总体未关账。

- 2026-10-06 Lead 终审（本轮）：原 Orca team 已结束，Lead 直接复核整个叠放栈 #599–#604。
  阶段 5 的两次 Recording 热 Query 丢失被定位为 Worker 端生产者用 `try_lock` 直接发送、与诊断线程每 10 ms 的刷新/轮询碰撞整包丢弃；
  满 CPU 负载下用发布版基线复现（来源 `workerPacket`）。修复落在阶段 4 的 #603（`b5947c95`）并合并进阶段 5：
  所有记录无锁入有界队列，仅诊断线程发送，满缓冲/包预算时保留批次到下一轮；Host 对混合批次只让未关联 Job 的记录等待。
  回归测试在旧代码上先失败（2 条丢失）；6 次满负载完整基线（168 个录制 Job）零丢失；
  修复后在 `e2ae3f2d` 上重建构建证明、重跑 12 项实验，覆盖全零、对照全部合格，修复前证据原样保留。
  workspace 单测 764 / Bun 1598 / Clippy / wire 86 / 六种前端选择 / Host 图 / 完整 Worker 门禁 / 6 项 spawned 真实进程检查全部通过。
  控制台会话全程锁定，原生 WKWebView/菜单/NSSavePanel 验收（`docs/LOCAL_ACCEPTANCE.md` 第 9 步）仍待所有者在解锁的桌面上完成。

- 2026-10-06 合入收口：#599–#604 依阶段顺序 squash 合入 `main`（`518ab453`、`7460a3e8`、`f5743d8b`、`b7a77495`、`e6c3ecde`、`d64e098e`）。
  叠放分支各加一个以 `main` 为第二父提交、树与原分支头相同的合并提交，再改基到 `main` 合入；
  每次合入后核对 `main` 的树与该 PR 头的树完全一致，因此 `main` 与经完整门禁验证的阶段 5 树相同。
  所有实现阶段已完成。剩余一项：所有者在解锁的桌面上按 `docs/LOCAL_ACCEPTANCE.md` 第 9 步完成原生 WKWebView/菜单/Editor/NSSavePanel 验收；
  可选实验（`tauri/tracing`、Instruments signpost、`samply`）未排期，不属于完成条件。

- 2026-10-07 原生 GUI 验收收口：所有者解锁后，在隔离标识的 `tauri build --debug` 包（`ae1ad524`、`847ea2e3`）与 `bun run dev`
  上完成 `docs/LOCAL_ACCEPTANCE.md` 第 9 步，覆盖 60 秒/Jobs 结束/600 秒/手动四种截止、晚到 Job 排除、Watching 快照与 10 分钟过期、
  NSSavePanel 取消/保存/失败、0600 与全字节哨兵扫描、他窗口与 Editor 路由、Generate、键盘、明暗/跟随系统、1080×700、profiling 五个区域与开发态状态栏。
  验收中发现并修复三处缺陷：WKWebView 里冻结状态不刷新且 Off 后采集仍开（[#606](https://github.com/prisena/prisena/pull/606)，同时修正摘要文字）、
  导出写出 schema 不允许的 `null`（[#607](https://github.com/prisena/prisena/pull/607)），均已原生复验。WebView 控制台未检查，其余省略项见
  [原生验收记录](observability-native-acceptance-20261007.md)。计划内阶段与原生验收全部完成。
