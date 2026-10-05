# 第5阶段线程与窗口调度：原生验收状态，2026-10-05

**当前状态：本阶段范围内的真实原生功能验收通过；Inspector callback 警告保留为观察，
Restore1 详细页追加检查因再次锁屏 blocked/未运行。**
2026-10-05 用户解锁后实际运行，12:13 与 13:11 的 locked 尝试仍是未运行的历史，
第3/4阶段验收和 Browser Mock 不作为本次通过证据。

## 解锁后实际执行与绑定

- 一次只读 console 检查：2026-10-05 13:22:15.076 CST（05:22:15.076 UTC），
  `IOConsoleLocked=No`；`CGSSessionScreenIsLocked` 此时不存在，不是 `Yes`。
  后续实际可访问的 WKWebView、原生 picker 和键盘/鼠标操作确认桌面可用。
- 原生操作：13:23:53–13:52:27 CST（05:23:53–05:52:27 UTC）；首次隔离/清理对照
  13:54:11 CST，锁屏追加尝试后的最终对照 14:04:28 CST。macOS 27.0.1（26A434）、arm64。
- 验收 checkout 干净：`95f49b46f2aa489576830aa3c6e0b3020acdec76`。
  配对构建源：`fb7fd51962906086ae55dc7a1facc7c7a96e7546`；实现代码
  `a2e9e0ad4929b5bedbeea0a43ac8547203ede6eb`。
  `git diff fb7fd519 HEAD --name-only` 只有文档；本次不重建、不重跑已完成自动门禁/探针。
- 配对 app、identifier、构建时刻、完整 Host/Worker SHA、buildId、protocol、选择和 profile
  与下方历史构建绑定完全相同。本次重新计算两份 SHA，`codesign --verify --deep --strict`
  与 Worker `--describe` 均成功；Host 启动行实际描述 build `b1a7b7de12888ca2` 和 `[parquet]`。
- 驱动：现有 Swift Accessibility 工具和真实 HID 键盘/鼠标，原生 Open/目录 picker；
  `screencapture` 只截任务 app 窗口。辅助程序及 demo 副本只在本任务 ignored target。
  不调用 WebView JavaScript 替代用户操作，不使用 Browser Mock。
- 第一批完成 inspection/线程/Run/失败取消。多 Window 驱动曾误选动态 AXWindows 索引，
  并在 picker 动画未完成时发送下一步，形成任务自己的重叠 picker；这些失败动作留在日志，
  不计通过。正常 Quit 后重开同一配对 app，改为唯一源名选择 Window、逐次确认 picker
  完成，第二批才取得下方真实排队/生成结果。没有用该驱动现象推断产品回归。

## 本次真实结果

| 用例 | 实际结果 | 本次证据文件（下方 evidence 根内） |
| --- | --- | --- |
| Startup、admitted Worker、confinement、native picker Open | 通过。Host build/插件/相邻 Worker 路径正确；Host PID 96619 `sandboxed=0`、实际 Worker PID 97036 `sandboxed=1`。picker 打开 tracked demo | `startup.ax.txt`、`opened.png`、`host.stderr.log`、`confinement.txt` |
| Overview/Schema/RG7/note Chunk/Page1 | 通过。6,000 行、12 RG、15 叶子、19 declared nodes；RG7 note 为 dictionary + 4 Data Page V2，Page1 真实 detail 有 42 B ZSTD sample、codec-decoded layout | `schema.*`、`rowgroup7.ax.txt`、`note-chunk.*`、`page1.*` |
| Preview | 通过。连续 0–49、50–99、100–149 of 6,000 | `preview0.*`、`preview50.*`、`preview100.*` |
| Settings 1→2→4→Restore1 / frozen values | 通过。真实键盘提交；Run 分别冻结 1/2/4/1，之后回访旧 Run 仍为 1。最后复启也为 1，外观恢复 System | `settings1/2/4.ax.txt`、`settings-restored1.*`、`query1/2/4.ax.txt`、`query-restored1.*`、`query1-revisited-after4.*`、`threads-restored-final.ax.txt` |
| Query 结果 / Plans / Arrow | 线程1 `COUNT(*) AS n FROM data` = 6,000；线程2元数据 COUNT = 12，Raw executed `ProjectionExec: expr=[12 as n]` over `PlaceholderRowExec`，context 为 row_groups；线程4窄列返回 12×2，row_group 0–11 / num_rows 500；Restore1 `SELECT * FROM row_groups` 返回 12×10，num_columns 15。1/2/4 的真实 Plans/Arrow 已打开；Restore1 原 Run 的 Summary/Results 已查，其详细 Plans/Arrow 页未重开 | `query1/2/4-plan-raw.*`、`query1/2/4-arrow.*`、`query-restored1.*` |
| light/dark、真实 minimum Window、键盘/滚动 | 通过。AX 实际尺寸 1080×700；新设置行和 frozen card 的 light/dark 截图可用，Executor 输入与 Tab 焦点可见；Run table splitter 的焦点/Tab 和真实滚轮可达后续行/Statement。恢复 1440×920、System、线程1 | `settings-min-light/dark.*`、`settings-minimum-focused/tab.*`、`run-min-light/dark.*`、`run-minimum-keyboard-focus.*`、`run-minimum-scrolled.*`、`appearance-restored-system-closed.ax.txt` |
| 失败 SQL、保留旧 Run、取消/恢复 | 通过。missing_column 返回真实 queryPlanningFailed，旧 Run Tabs 仍在；hold 到 Running 后 Cancel query → Query canceled；随后 SELECT 2 AS n 返回 2 | `query-failure.*`、`query-held.*`、`query-canceled.*`、`query-recovered.*` |
| 真 owning Window 排队/FIFO | 通过一次确定性原生功能用例：main Window 的 A1/A2/A3 为三个不同本地源/合法 Sessions；Native New Window 的 B1 为独立 owning Window/Session。13:42:38 A1 Running，13:42:42/45 A2/A3 Queued，13:42:49 B1 后到 Queued；取消 A1 后 B1 返回 21、A2 Running、A3 仍 Queued；取消 A2 后 A3 才 Running，最后取消 A3。没有创建 detached Editor Window 充当公平桶 | `fresh-A1-running.*`、`fresh-A2/A3/B1-queued.*`、`fresh-B1-completed-beforeA2.*`、`fresh-A2-running-afterB1.*`、`fresh-A3-stillqueued.ax.txt`、`fresh-A3-running-afterA2.*`、`host-batch2.stderr.log` |
| Generate SF0.01 / 独立回读 / nation | 通过。八个 Parquet 输出原子发布；DuckDB 1.4.4 回读 region/nation/supplier/customer/part/partsupp/orders/lineitem = 5/25/100/1500/2000/8000/15000/60175；原生点击发布行打开 nation，Query 返回 25、ALGERIA | `generator-sf001-complete.*`、`duckdb-readback.json`、`nation-open.*`、`nation-query.*`、`generated/phase5-sf001/parquet/` |
| SF1 cancel | 通过。13:48:32 实际 staging 内已有四个文件，目标 phase5-sf1-cancel 尚未发布；Cancel generation 后观察 Canceled，staging 清空，目标仍不存在 | `sf1-cancel-live.json`、`sf1-cancel-running.*`、`sf1-cancel-draining.*`、`sf1-cancel-terminal.*`、`sf1-cancel-clean.json` |
| SF1 写入时关闭最后 Window | 通过。13:52:25 先捕获真实 live staging/Generating，再 closewindow；13:52:27 staging 无残留、phase5-sf1-close 不存在，Host 4447 与 Worker 4870 已退出 | `sf1-close-live.json`、`sf1-close-running.*`、`sf1-close-clean.json`、`window-close-cleanup.json` |
| Native/Vite 日志、专用 Inspector | 已运行。原生日志非性能行只有正确 Worker description，无 crash/panic/新的 native error；Vite code143 是主动 SIGTERM。真实 Web Inspector 的 Errors 筛选为空；Warnings 有 Tauri missing callback id，见下方观察，不声明控制台无告警 | `host*.stderr.log.non-performance.txt`、`vite.log`、`inspector-console.ax.txt`、`inspector-batch2-state.ax.txt`、`inspector-batch2-errors.*`、`inspector-batch2-warnings.*` |

线程值与物理计划/Arrow 均来自实际 Run。以上只证明 native 功能与冻结值，不以 UI 或线程
采样证明 runtime 并行、线程总上界或取消延迟；这些独立证据保留在[测量记录](plugin-followup-executor-scheduling-measurements-20261005.md)
和已有 in-crate/真实 Host 排空测试。hold 只用于确定性功能排队/取消，不产生性能数字。

## 观察与未覆盖

- 专用 Inspector 第一批显示 17 个 Tauri callback 警告；第二批显示 5 个（四条可见消息，
  第一条重复两次），文案为 missing callback id。第二批 Errors 筛选无记录。
  已保存真实 AX/截图；警告的根因及是否本阶段回归尚未证明，没有凭警告改生产代码或把
  它称为旧问题。第一批 `inspector-console-real.png` 实际截到了另一任务 Window 的 picker，
  不作为 Console 截图；Console AX 有效，第二批正确窗口截图是专用 Inspector 证据。
- 多 Window 原生只跑两个 owning Windows、四个合法 Sessions 的一次确定性次序；
  三 Window/五 Session、重复性能样本及 policy/close/cancel 边界仍是独立 Host 测量/单测，
  不冒充 native。未运行 detached Editor Window 的完整视觉矩阵。
- Restore1 原 Run 的详细 Plans/Arrow 页未重开；该 Run 的 frozen1/12×10 Summary/Results
  已核对，线程1的另一个 Run 已实际打开 Plans/Arrow。文档复核发现该细节后，再启动同一
  配对 app 追加检查；AX 无法激活（activate=false、focused Window role 为 AXApplication），
  2026-10-05 14:03:20.583 CST 的一次只读 console 检查为两个 locked 字段均 `Yes`。
  追加 app 仅完成 description/启动，没有 Query/设置/Run 用例运行；立即停止其 app/Vite/
  caffeinate，未等待、循环监视或更改权限。证据 `extra-console-state.json`、`extra-startup.*`、
  `host-extra.stderr.log`；这一缺口仍为 blocked/未运行，不以先前线程1页替代该次 Run 的细查。
- row_groups 列补全、远程 S3/credential-vault、release app、开发 CSV native UI、
  全部尺寸/主题/布局矩阵、原生线程计数/CPU/footprint 与取消时延性能未运行。
  本次不扩大远程、分发或性能验收边界。

## Lead 合入复核与 callback 诊断（2026-10-05）

Orca Worker 在 `e8cde74a` 完成一次有界诊断，未启动 app、修改生产代码或重复原生验收。
两批日志的 12 个 Query 均有 WebView `terminalObserved`；7 个成功 Query 均有
`resultBridge` 和确认记录。一个 generic live-read 的调用路径未传入 performance context，
只有成功的 nativeWatch/nativeFetch，不能把这项遥测缺口当作终态丢失，也不能声称所有
Job 都有完整的 WebView 遥测。8 个警告 callback ID 没有注册/删除或 payload trace，
无法归属 Job Channel、事件订阅或 invoke；未证明原生警告同因。

快速差分测试加载实际 `connectApplicationSettingsChanges`、锁定的 Tauri API 与 native
事件脚本，只控制 IPC/eval 排队：订阅期间选定的 emission 在退订后到达，会产生同文警告。
在原 main `7eddb697` 和本实现都能复现；将 emission 选择移到退订之后则没有警告。
正常 Job Channel 的 submitted/queued/running/completed/end 共 120 种投递次序，以及
failed/canceled + end 均正常结算。另一方面，替换 document realm 也会产生同文警告并
留下未完成的旧 promise。这些是受控边界测试，不是原生事件重放，不能证明本次警告无害，
也不能据此排除所有时序回归。两边分类测试各 7 passed / 379 assertions；要求该退订
用例零警告的判别断言在两边均 exit 1，未把它说成修复后的通过。

Lead 接受本阶段交付：本次 Query 终态/结果交付有独立证据，线程/冻结/调度及完整生成
清理流程已实测，没有证据支持因警告修改 A1/B1 或静音框架警告。Restore1 的设置恢复、
冻结值和结果已核对，初始线程1及2/4的 Plans/Arrow 已实看；原 Run 的重复详细页检查
仍未运行，作为披露的重复检查缺口，不再要求重新解锁。警告归因保留为后续问题；若继续
排查，最小下一步是在 Inspector 警告位置捕获 callback 类型、Job/event 身份及导航记录，
再决定单独修复和定向原生复验，不采集 SQL、凭据或完整 payload。

诊断材料保留在本 worktree 的 ignored `target/followup5-callback-analysis.md`、
`followup5-callback-prototype.test.ts`、`followup5-callback-evidence.json` 与
`followup5-callback-loop-results.json`。生产依赖、源码、原生绑定及此前证据均未变化。

## 隔离与清理

没有改生产源码、默认值、依赖/锁文件、fixture、权限、CSP、vault 或系统持久锁屏设置。
只用独立 identifier 设置、任务生成目录和 app。临时 caffeinate PID 96449 已退出；
Vite PID 96450 及其进程组已停止，追加 caffeinate 12060/Vite 12061/app 12075 也已停止，
1439 无 listener。已执行的两批 app 的 Host/Worker 与追加 app 均已退出，
没有本任务 AX/Inspector/临时任务页残留；没有 watcher。

13:54:11 与 14:04:28 CST 两次对照显示正式 `app.prisena.desktop` 目录完整 metadata 未变；根 normal
`target/debug/prisena`、`target/debug/prisena-default-worker` 与 canonical fixture SHA 均未变。
根 main 仍干净，`7eddb6975a7d07adefa546a8b4c2c4f9f63183ca`。成功生成样本和截图/log
保留 ignored target，不提交二进制。剩余空间约 14 GiB，无新的 app 构建缓存或其他 worktree 清理。

本次 evidence 根（相对此实施 worktree）：
`target/native-smoke-followup5-execution/evidence-unlocked-20261005/`。
索引 `acceptance-summary.json` 含实际 case 证据写入时刻；`artifact-check.json`、`console-state.json`、
`isolation-before/after.json`、`process-cleanup.json`（首次清理另存 `*-135411.json`）、
`window-close-cleanup.json`、`extra-console-state.json`、`actions.log`
与具体用例的 AX/截图一并保留。配对 app facts 在该目录的上一层。

## 此前 locked 尝试（历史，非当前状态）

以下保留 12:13 与 13:11 当时的未运行状态、证据及后续计划，不能计入此次通过。

<details>
<summary>12:13 / 13:11 locked 完整历史</summary>

**状态：blocked，原生界面用例全部未运行。** 此记录保留实际锁屏事实和新配对产物，
不是通过记录；第3/4阶段的旧验收不延伸到本次实现。

## 实际状态与构建绑定

- 只读检查：2026-10-05 12:13:58.731 CST（04:13:58.731 UTC），
  `IOConsoleLocked=Yes`、`CGSSessionScreenIsLocked=Yes`。因此没有启动 AX/WKWebView 用例。
- 实现提交：`a2e9e0ad4929b5bedbeea0a43ac8547203ede6eb`。最终代码/测量驱动提交：
  `fb7fd51962906086ae55dc7a1facc7c7a96e7546`。后者只增加真实 SQL 的取消时点参数，生产与 UI 源码相同。
- 新产物实际构建 UTC：`2026-10-05T04:50:08.434060+00:00`，debug Host 与
  `build-configs/parquet-development.json` 的 Worker。不是 release app。
- App：`target/native-smoke-followup5-execution/Prisena Followup5 Execution Smoke.app`；
  identifier `app.prisena.followup5-execution-smoke-20261005`；新空闲 Vite 端口 1439。
- Host 完整 SHA-256：`330f5eeaceea41659b5133359c14dcd8b9b2db49a50c178345f3f35b4b118d37`。
- Worker 完整 SHA-256：`e1a54df1c54dbe94e283892ca5b6c5429374f0730be2dad4bcfe02f532e2298b`。
- buildId `b1a7b7de12888ca2`，protocol `prisena-worker-protocol-v3`，选中 `parquet`，
  Query settings profile v2。`codesign --verify --deep --strict` 通过，Worker `--describe` 成功，
  Host 含独立 identifier，Worker 动态链接仅系统库。App 没有启动；这些是产物检查，
  不证明本次 app 的 Worker startup/confinement 或 WebView bridge。
- canonical fixture 未改，SHA-256
  `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`。

## 用例范围

| 用例 | 本次原生结果 | 独立证据边界 |
| --- | --- | --- |
| app startup/Hello、Worker confinement、native picker | 未运行 | 新 Worker 在 spawned Host 烟测中启动，不包含 app 或 picker |
| Settings 1→2/4、旧 Run 冻结值、计划/Arrow/结果 | 未运行 | 设置/冻结/Run UI 单测和真实 Host Query；Browser Mock 仅设置呈现 |
| Open、Preview 三窗、Row Group/Chunk/Page detail | 未运行 | spawned Host 烟测另有 Open/Preview/Document/Page 证据 |
| 失败 SQL、取消后恢复、保留旧 Run | 未运行 | 自动 Host 排空测试和真实 SQL 取消测量另记 |
| Generate SF0.01、DuckDB 回读、打开 nation | 未运行 | spawned generation 不是 native picker，也不替代 DuckDB native readback |
| SF1 取消/写入时关窗、staging 无部分发布/进程退出 | 未运行 | 原有 generation/drain 自动门禁通过；本次原生行为未覆盖 |
| 多 Window 排队公平 | 未运行 | 实际 Host API 的不同合法 Session/拥有 Window 队列测量另记 |
| native light/dark、1080×700、WebView 控制台/日志 | 未运行 | 浏览器呈现不是 WKWebView native 验收 |

远程 S3、release app、多窗口完整视觉矩阵和开发 CSV native UI 不在本次验收范围。

## Browser Mock 呈现与隔离

只打开本任务的 localhost 标签页，观察新设置行 1→2→4→Restore 1、键盘 Tab 提交，
light/dark 和 1080×700 下的滚动/焦点均可用。控制台唯一 error 为 dev favicon.ico 404。
截图在 ignored evidence 的 `browser-settings-*.jpg`，这是呈现证据，不算 native 通过。
自动审批拒绝列出已有标签页（可能读取用户私密标题/地址）；使用新建的本地任务页完成检查，
没有重试列举或读取其他页。该标签页与自己的 Vite 已停止。

没有改权限、CSP、系统锁屏设置、vault、正式 app 数据或 fixture。临时 caffeinate PID 39967
于 12:19:54.563 CST 停止，没有 watcher。隔离 app 没有启动，也没有创建它的设置/vault。
正式 `app.prisena.desktop` 目录只记录 metadata；13:00 CST 结束检查 metadata 与根默认
debug Host/Worker、canonical fixture SHA 均未变，无本任务 Worker/app/Vite 残留。
证据：ignored `target/followup5-execution-evidence/native-lock-state.txt`、`native-blocked.json`、
`browser-visual.json`，以及产物目录的 `build-facts.json`、`binaries.sha256`、`codesign-current.txt`。

下一步是 Mac 解锁后直接复用本次新配对 app，完成表中全部 native 用例；此前通过与 Browser
Mock 均不替代这一门禁。


## #595 复核后续验收检查（2026-10-05）

Lead 已 push `dfb038dc` 并创建 [#595](https://github.com/prisena/prisena/pull/595) draft。
本轮 checkout `dfb038dcf56abedf5c00446d0783723b5f1e1cae`，只修正文档；配对 app
仍绑定 `fb7fd51962906086ae55dc7a1facc7c7a96e7546`，source/SHA/codesign/describe 不变，
不因文档修改重建。

完成文档后于 2026-10-05 13:11:40.540 CST（05:11:40.540 UTC）仅一次只读 console
检查：`IOConsoleLocked=Yes`、`CGSSessionScreenIsLocked=Yes`，ioreg exit 0。
因此 native 界面用例仍 blocked/未运行；没有启动 app、Vite、AX、Inspector、caffeinate、
watcher，也没有等待或调整权限/锁屏设置。本节不改变前面的未运行表或 12:13 的历史尝试。
新证据在 ignored `target/followup5-execution-evidence/native-console-followup-20261005T051140Z.json`。
待用户解锁后续派，复用现有 app 完成本阶段实际 native 验收，再由 Lead 合入。

</details>
