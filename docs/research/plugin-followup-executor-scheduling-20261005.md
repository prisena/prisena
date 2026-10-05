# 第5阶段实施：线程与窗口调度，2026-10-05

这是已合入 #594 的[测量与设计](plugin-followup-runtime-policy-20261005.md)之后的新实施阶段。
所有者要求先落地线程和调度改动，范围为 A1 与 B1；#594 的历史样本和设计原文保持不变。

## 实现与边界

A1 在共享 SDK 中集中构建每 Query 的 runtime。`queryEngine.executorThreads`
默认为 1，保留 current-thread builder；2–16 使用明确 `worker_threads(k)` 的
multi-thread builder。有限上界 16 与现有 Query slot 的工程上界对齐，不自动占满 CPU。
调用线程、每个 runtime 的 nested blocking（显式保留原默认上限 512）、主 runtime 的
结果收尾另算；这不是进程线程或 CPU 总预算。每个 execute 调用持有并同步 drop runtime，
取消、失败、源 fence 和 owner release 均先排空再返回，不使用 background shutdown。
现有 drain 超时仍使 epoch 失败。

声明、设置持久化、typed i18n 设置目录、Host 冻结快照和 Run 使用同一项值。
旧文档没有该字段时缺省为 1，不做迁移写；设回 1 则移除 override。
Parquet 与开发 CSV 均声明五项公共设置。设置 profile 升为
`settings.datafusion.<format>.v2`；Operation contract 已有的 scheduling semantic
revision 升为 v2，protobuf 保持 v3。BUILD_ID 由实际 contract 源码计算。
没有新的 authority、存储或 lifetime 契约，因此内部实现与已有 revision 的同步记录在
本文和拥有文档，没有另写 ADR。生成 schema/wire 通过现有命令再生，注册生成器的保留 key
列表加入 executorThreads；Worker 的 Rust catalog 也拒绝冲突和改变引擎范围。

B1 保留唯一的有界 admission queue、所有预留和容量，在每个 Operation class 内按
`owner_key.window_id` 轮转，同 Window FIFO。Editor Window 沿用其 Workspace 的真正 owner。
每类只有 pending Window ring 和一个 last-started cursor；空 queue 仍保留最后启动者以免它
再次入队抢走其他窗口的轮次，空 bucket 会移除。Process/window release 清除其 cursor；
queued cancel、Session 退休和 policy 修改继续走现有清理与准入路径。
远程 credential wait 仍占 slot/permit，算一次启动机会。已 Running 的 Job 不抢占，
唯一 Query slot 内的长 Query 仍让别的窗口等待；其他 class 保留独立 eligibility。

`queryConcurrency=1`、`queryExecutionSeconds=null`、`targetPartitions=0` 和内存默认值未改。
Partitions 是 DataFusion 的分区数，0 保留它从 CPU 数选择的默认；分区共享配置的执行线程。
A2 共享 executor、B2 进程 CPU/内存/RSS 预算和新产品默认值均未实施。

## 判别性证据

- SDK 测试检查 1 的 RuntimeFlavor 和 2/4 的真实同时进入与不同线程 ID；非法设置被拒绝。
- SDK 通过 on_thread_start/on_thread_stop 计数，以及 pending async task 和受控 nested blocking
  guard 验证 runtime drop 等完任务和线程。测试不会仅以顶层 future 返回证明停止。
- 真实 Host API + shared Query executor 的失败、取消、owner close 测试，保留一个受控 nested
  blocking task，验证 Host 终态或下一个 Window 的许可出现前必须排空。
- 合法不同 Session 的 Query 轮转测试涵盖 A Running、A2/A3 排队后 B/C 到达、同窗口 FIFO、
  关闭 owner、增减 slot、无抢占，以及空 bucket/permit 清理。确定性测试用 gates，性能探针不用 hold。
- 设置迁移、范围、还原默认、旧快照冻结、插件保留 key 与实际五项引擎设置组合继续验证。
  24 KiB settings、60 KiB Run 和最宽 Submit 边界不缩小，仍走 contract validator。

Run Summary 读取已验证的 Rust QueryRun settings；新值不改变旧 Run，Mock 没有该
快照时不编造一份。表格维持 64 项有界 collection，源 key 和值作为证据原样显示。

2026-10-05 的真实 Host 排空测试通过。把生产 Query executor 临时变为
`shutdown_background()` 后立即返回，测试在“Host 已提前终态”的断言失败（exit 101），
恢复后再次通过。证据在 ignored `target/followup5-execution-evidence/drain-mutation.log` 与
`drain-restored.log`，变异未提交。此前测试只等待 live guard 数 2，会漏过失败时 async guard
已退出的短暂状态；改用累计 entered 计数，live guard 用于排空断言，避免把该测试竞争当成产品缺陷。

完整自动门禁、最终源提交、测量与配对构建绑定已记录在下文；2026-10-05 解锁后本阶段
真实 native 功能验收通过。历史 locked 尝试不计通过，Inspector callback 警告和未覆盖项单列。


## 自动检查与构建绑定

- 实现提交 `a2e9e0ad4929b5bedbeea0a43ac8547203ede6eb`；最终代码/驱动提交
  `fb7fd51962906086ae55dc7a1facc7c7a96e7546` 仅给探针加 50/200 ms 取消时点参数，
  生产与 UI 源码、两份配对 native 二进制摘要均相同。
- Rust workspace：634 passed、0 failed、10 ignored；fmt、workspace all-targets Clippy 通过。
- `default-worker:check`：全部 10 个选择的图、check、conformance/tests、all-targets Clippy
  通过，累计 513 passed、0 failed、65 ignored。后续探针参数再经带 parquet/csv、Query、
  Generate/test-controls 的 all-targets Clippy 编译；Python py_compile/--help 通过。
- Bun：1433 passed、0 failed；build（TypeScript、Vite、plugin imports、dist 无 Mock）通过。
- wire、format-plugins、frontend-selection、format-host（两种 macOS target 的 engine-free 图）、
  marks 通过。schemas/wire 用现有 write 命令再生；声明注册生成器输出无 drift。
- workspace 的默认 Worker 测试选择不含产品 Query；真正 shared Query/排空用例由
  `default-worker:check` 的 parquet Query 选择和 spawned probes 覆盖。测试合计包含重复选择，
  不作为唯一测试数。未为了形式重复未变的前端/Host 门禁。
- 编译日志有大型未优化测试二进制的 linker `__eh_frame` 提示，Vite 有 chunk-size 提示；
  无新增 Clippy warning。此前失败的测试等待条件与沙箱 actool 尝试保留日志，不计通过。

[原生验收](plugin-followup-executor-scheduling-native-acceptance-20261005.md)：12:13 与 13:11 CST
locked 尝试未运行；13:22 一次只读检查已解锁，13:23–13:52 用新配对 app 实际完成 Open/
Preview/Page、线程1/2/4与 Restore1/旧 Run 冻结、真实 Plans/Arrow、失败/取消恢复、两个 owning
Windows/四合法 Sessions 的轮转/FIFO、Generate/DuckDB/nation、SF1取消/关窗、minimum/light/dark
与专用 Inspector。Errors 筛选为空，callback 警告保留为未定根因的观察；细节与未覆盖见该记录。
验收 checkout `95f49b46` 相对配对源 `fb7fd519` 仅文档差异，不重建或重复已有门禁/探针。


## 实际测量与收尾

[完整测量](plugin-followup-executor-scheduling-measurements-20261005.md)绑定最终干净代码提交
`fb7fd51962906086ae55dc7a1facc7c7a96e7546`，harness 摘要
`98660a1cabd42b085bea2e673a3fa56f5c1471f88239f9b79b9d346dcd8cd9bd`。
spawned release Worker 的完整 SHA-256
`7b59fdba0c6691b7fa07237e3435f9aaca20c06a99376b8131ff101e6c949a66`，
buildId `b1a7b7de12888ca2`。新 200 ms 与 50 ms JSON 分别保留，不覆盖历史。

- 线程 1/2/4 的 CPU 聚合 execution 中位数为 211 / 125 / 81 ms；长连接为
  570 / 333 / 190 ms。CPU 总量增加，1 分区聚合保持约 200 ms。
- 首轮 4 线程在 200 ms 取消点前完成，0/5 形成；补测记录 50 ms 取消点后各 k
  5/5 形成。取消→终态为 523 / 127 / 146 ms，不能宣称取消已解决。
- 两个真实长 CPU Query 同时运行，单条比独跑慢；默认并发仍 1。合法三 Window、
  五 Session 队列的全部测量轮次形成，实际启动 A1→B1→C1→A2→A3。
- 最终优化 harness 对 release 与新配对开发 Worker 的三条 spawned 烟测各 3/3 通过：
  Open/Document/Page/Preview/Query、Generate、loss/retry/进程回收。
  不包含 native picker/WKWebView/Tauri Channel。

原生运行前的 13:00:07 CST 历史清理检查无 app/Worker/Vite 残留，1439 无 listener，
caffeinate 已退出；新 native app 未启动。正式 app 目录 metadata、根 normal debug Host/Worker
SHA 与 canonical fixture SHA 均与本任务记录的 before 相同，根 main 干净且仍为
`7eddb6975a7d07adefa546a8b4c2c4f9f63183ca`。未改其他 worktree/缓存、正式设置/vault、权限
或持久锁屏设置。证据 `isolation-before.json`、`isolation-after.json`、`process-cleanup.json`
在 ignored target，二进制/日志/截图不提交。只使用本任务可重建缓存（独立 target、jobs=2），
保留日志和新配对产物供解锁后续验收；可用空间约 14 GiB。

代码、自动门禁、真实 Worker 测量和本阶段范围内的 native 功能验收已完成；
交付于 [#595](https://github.com/prisena/prisena/pull/595)，Lead 已接受本阶段验收。
有界 callback 诊断确认本次 12 个 Query 均观察到终态、7 个成功 Query 均交付并确认结果；
实际警告 ID 仍未归因，不声称所有警告无害。原生记录保留诊断边界及后续定位方式。
13:54:11 与 14:04:28 CST 的本次清理/隔离对照确认 app/Worker/Vite1439/caffeinate 全退出、正式 app metadata
与 root debug/fixture SHA 未变，根 main 干净。证据在本 worktree ignored
`target/native-smoke-followup5-execution/evidence-unlocked-20261005/`；原有 locked/Browser Mock
记录保留。没有改源码/默认值，不重复全量检查。native 三 Window/重复性能、远程、CSV/release
和 Restore1 原 Run 详细 Plans/Arrow 的追加检查（14:03 再次锁屏，blocked/未运行）等边界，
以及 Inspector callback 警告均在原生记录中明确，
不把这些列为通过。
