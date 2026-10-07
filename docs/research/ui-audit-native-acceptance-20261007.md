# UI 巡检阶段 2–5：原生 GUI 验收，2026-10-07

验收源：`5b76c9abc8ffedd8037b868585d20a27c39414a3`（[#619](https://github.com/prisena/prisena/pull/619)）。
本记录补充[执行台账](ui-audit-improvement-plan-20261007.md)和
[阶段 3 诊断](ui-audit-phase3-diagnosis-20261007.md)。阶段 1 的既有原生验收仍绑定 `ebdd36eb`。

后续 N01 状态：原始 `5b76c9ab` 验收结论和未通过项保留；
[Owner/Editor callback realm 根因与修复对照](#n01-后续根因与原生复核2026-10-07)
已经完成，Open/settings 的 warning counter 由基线 5 降到 0。

阶段 2、阶段 4 的指定交互和阶段 5 的证据呈现通过原生 WKWebView 复核；阶段 3 的 Worker 丢失
不再污染后续 capture。回调 warning **仍存在**，已找到第一个 warning 的事件归属，但尚未确定
其原始注销/迟到交付的完整因果链。另记录 Recording 的尾部标记策略和最小窗口 Plans 的布局缺陷。
这些是初次验收的结论；各项后续状态单独记录，不改写原始测量。
初次验收 PR 只提交记录，不修复新发现的问题，也不将部分通过写成全部通过。

## 构建、隔离与证据

- 单一 `tauri build --debug` bundle，默认完整 Parquet selection，普通生产前端；没有 Browser Mock、
  开发 Query hold 控件或 React profiling。构建成功，ad hoc 重签与 `codesign --verify --deep --strict` 通过，
  用 `open -n` 启动。identifier：`app.prisena.audit.native.20261007`；productName：`Prisena UI Audit Native`。
- Host SHA-256：`55d6fa83a2ce8a14d5228be4b910705b6e913af24d0dfdf02f438937fd6d3f50`。
  Worker SHA-256：`9e48ef1cba0b8dcd4827ad9fea3262972ecbbbbe261972278fc8f87612f35159`。
  实际 manifest 的 buildId：`11e3b97a8ce2e04c`；buildProfile：`debug`；frontendBuild：`normal`。
  OS/architecture：**macOS 27.0.1 / arm64**，来自实际导出的 environment。构建时 tracked 源码无 dirty 变更，
  只有忽略的隔离身份/debug Worker 配置 overlay。
- Host PID `81712` 从冷启动一直保持到验收结束；第一个 Worker PID `84106`，Retry 后为 `89186`。
  SIGKILL 前分别确认父 PID 和隔离 bundle 内的完整 executable 路径，没有杀其他 Host 的 Worker。
- 设置与 vault 路径仅为新建的 `~/Library/Application Support/app.prisena.audit.native.20261007/`。
  未使用凭据或远程连接，未操作所有者的真实设置、vault、Keychain 或 AWS 文件。
  数据是复制到证据目录的 `test-data/prisena-demo.parquet`，以及本次生成的 Tiny TPC-H。
  demo SHA-256：`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`，副本与 tracked 文件逐字节一致。
- 证据统一留在主仓库的忽略目录 `target/ui-audit-evidence/native-20261007/`；下文文件名均相对此目录。
  `binding.json`、`build-overlay.json`、`build.log` 绑定构建；`actions.log` 保留每步 AX/键盘动作和时间。
  截图有原尺寸 `.png` 与查看用 `-small.png`；同名 `.ax.txt` 保留 AX 树。截图、导出和 bundle 不入 Git。
- 每个 flow 开始检查 `locked=0 onConsole=1`，期间没有锁屏。使用 Lead 的 `caffeinate -d -i -t 10800`
  （PID `75257`），没有另启 worker-owned caffeinate。键盘前检查 frontmost 或直接投递 App PID；
  原生组合键逐个按 modifier。界面操作使用 AX press/focus/value 与键盘，不用 frame 点击。

构建命令在独立 worktree 中执行，忽略的图标资源复制自主仓库；配置 overlay 只改变隔离身份和 debug Worker 构建命令：

```bash
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target \
bun run app:build --debug --bundles app \
  --config /Users/xunixhuang/Source/mine_project/prisena/target/ui-audit-evidence/native-20261007/build-overlay.json
```

## 阶段 2：失败指导与 Run 名称，通过

1. Open demo 后运行 `SELECT * FROM missing_ui_audit`。Query 区只有一份主要失败提示，指导检查表名、列名；
   实际表为 `data`、`row_groups`、`column_chunks`、`pages`，`data` 在首位。展开详情显示原文
   `queryPlanningFailed (sql)`。当时显示的 Query 界面没有额外 shell 错误 banner；未单独展开 Properties 复测。
   证据：`13-query-failed`、`14-query-failure-details`。
2. 修正为 `SELECT COUNT(*) FROM data`，真实结果为 6,000，Run Result 保留一行；返回 Query 页后失败清除。
   证据：`15-count-success`、`16-query-failure-cleared`。
3. 三种不同 SQL 的成功 Run 保留并可辨识：
   - Run 1：`SELECT COUNT(*) FROM data`；
   - Run 2：`SELECT vendor_id, COUNT(*) AS trips, SUM(fare_amount) AS total FROM data GROUP BY vendor_id ORDER BY trips DESC`；
   - Run 4：`SELECT vendor_id, trip_distance FROM data LIMIT 5`。
   Tab、页头/面包屑、⌘P Quick Access 和结果 context 共用序号及 SQL 摘录；精确 handle 保留在 AX help/hover
   和 Run context 中。Run 1 的 handle 是 `job-handle-ed2455f6b1fa233c1657a5be51bbdcc5a134`。
   证据：`17-run2-multi-operator`、`23-run4-distinct-sql`、`24-quick-access-three-sql`、`42-result-normal`。
   Run 3 是自动化第一次改 SQL 后提交过早造成的重复 Run 2，未将它当作第三种不同 SQL；之后使用 AX 值回读确认。
4. Run 4 移到 Editor Window，序号、SQL 名称和身份保持；返回 Owner 后再关闭 Editor 通过。
   `33-editor-window-open`、`34-editor-returned`、`35-editor-closed`。长 `generate_series` Query 的 Cancel
   显示 Query canceled：`26-query-running-cancel`、`27-query-canceled`。

以上包含 Light 大窗口及 Dark 最小窗口中的 Run 呈现；没有以截图替代真实执行结果。

## 阶段 3：capture 代际通过，回调仍待根因确认

### 同一 Host 的真实 capture

Editor Window 在 C01–C05 期间保持存活，保留旧 Run；故障后旧 Session 仍 Lost。第一次 SIGKILL 发生于
正在执行长 Query 的 C02，随后 Stop/export；C03 不创建新 Worker；之后 Retry/Open/COUNT，再分别录制 C04、C05。
Watch/Save 实际在 C01–C05 之后执行，未另跑原定 Watch 先于首次 loss 的完整冷启动顺序；首个 warning 早于两者。
每份 JSON 由真实原生 NSSavePanel 导出，canonical manifest 在 `prisena.manifest`，没有改写覆盖计数。
表中的 C 编号是证据文件编号，不冒充未导出的 Host 内部 generation/token。

| 导出 | 实际操作 / endReason | closedRealms | missingFinal | invalid | workerTailUnavailable |
| --- | --- | ---: | ---: | ---: | ---: |
| `C01-normal.json` | 正常 Worker COUNT / `manual` | 0 | 0 | 0 | 1 |
| `C02-worker-loss.json` | 录制中杀 Worker / `manual` | 1 | 0 | 0 | 1 |
| `C03-no-worker.json` | 同一 Host，无新 Worker / `manual` | 0 | 0 | 0 | 1 |
| `C04-after-retry.json` | Retry/Open/COUNT / `manual` | 0 | 0 | 0 | 1 |
| `C05-after-retry-second.json` | 再次 COUNT / `manual` | 0 | 0 | 0 | 1 |
| `C06-deadline.json` | 60,000,000 μs / `deadline` | 0 | 0 | 0 | 1 |
| `C07-watch-snapshot.json` | 保存过去 30 秒 / `watchingSnapshot` | 0 | 0 | 0 | 0 |
| `C09-watch-query.json` | Watching 中真实多算子 Query / `watchingSnapshot` | 0 | 0 | 0 | 0 |

`capture-coverage-summary.json` 保留每份导出的 SHA-256、完整 coverage、clocks、Worker report/record 数。
C01、C04、C05 各有 19 条 Worker record，clock 均 aligned；C09 有 19 条 Worker record、18 行 Worker report，
Worker clock aligned、uncertainty 62 μs。C07 的保留窗口没有 Worker record，不用它单独证明 Worker 对时。
C08 只做取消保存与 Copy summary，原文在 `C08-summary.txt`，没有 canonical JSON，因此不填它的 manifest 计数。

**通过项**：故障 capture 诚实保留闭合来源 `1/0`；后续无 Worker 和两次 Retry 后的 capture 均 `0/0`，
不会继承旧诊断端点；Owner/Editor 的真实 final 没有缺失。`worker-kill.json`、`worker-retry.json` 与
`37-worker-lost`、`40-reopened-new-session`、`41-count-after-retry` 绑定进程及真实重试。

**N02 / 预期 Host 策略，非缺陷**：原指定的“正常 Recording 的 workerTailUnavailable 为 0”预期不正确。源码
`src-tauri/src/performance_capture.rs` 的 Stop 分支在 `worker_gate_view().1.is_some()` 时 drain 后无条件调用
`note_worker_tail_unavailable()`，deadline gate 也调用它；这包括 C03 无活 Worker 的情况。
Watching snapshot 不走此 Stop 分支，所以 C09 为 0。该计数不能归因于 #618 的未发送探针，
也不能据 aligned clock 反过来清洗尾部标记。Host 不等待 Worker final flush，保守标记尾部不可用，
即使没有 Worker 参与也标记；Watching 快照不使用该标记。Lead 已确认这是预期策略，产品与原始计数不变。

### 第一个 Tauri warning 的归属

冷启动打开 Web Inspector、开启 Preserve Log；在用户交互前安装 Symbolic Breakpoint：
`^(registerCallback|unregisterCallback|runCallback)$`。condition 只向最多 2,000 条的本地数组记录
callback id、live id、函数来源、时间和栈，返回 false；没有 monkeypatch Tauri 或抑制 warning，也不记录业务 payload。

- 第一个实际 warning id 为 **2995146472**。第一次缺失交付记录在 `performance.now()` 246,506 / 246,690 ms，
  栈为 `runCallback@user-script:5:282:5` → `value@user-script:5:366:51` → `tauri://localhost:1:90`。
  原生事件表把它对应到 **`format-capability-directory-changed`，eventId 20**；交付时 callback Map 中没有它。
  它在 Open 阶段已出现，早于 Cancel、Editor Window、capture 与 Worker SIGKILL，不支持把它与 Worker loss 直接关联。
  `21-first-callback-warning`、`callback-log-first.json`、`callback-event-registry.json` 保留 warning、栈和归属。
- 随后可见 warning 的另外三个 id 也属于该目录事件；另外 12 个 id 属于
  `prisena://application-settings/changed`。停止第一轮前 Console counter 为 **78**，AX 可用的 warning 字符串为
  **37 条 / 16 个 id**。不把 AX 37 条声称为完整 78 条 Console 导出。
  `112-console-before-reload`、`console-before-reload.txt`、`callback-event-registry-before-reload.json`、`callback-summary.json`。
- 首个 id 的注册/注销在断点安装前，未捕获它的 native unlisten Promise 结果。
  第一组日志后来达到 2,000 条 cap，另保存第二组 1,433 条，仍存在中间证据空窗。
  因此已确定**事件监听归属**，尚不能在排队交付、unlisten 未完成/失败或 realm 生命周期之间确定根因。
  Job Channel 的 end 在后续重测中正常注销；不能把这些事件 warning 改称 Channel 泄漏。

主要验收与 C01–C09 完成后，保留同一 Host，更新 condition 后主动 reload Owner，使断点从新 realm 的 bootstrap
开始生效；重新 Open/COUNT，再仅杀其子 Worker，并检查无 Worker 的 Settings。此轮 333 条记录未达到 cap，
没有新缺失 callback，Console counter 仍为 78；七个被观测的 event unlisten 均走 resolve callback，2–3 ms 后回复 null。
这些是该轮菜单/Settings 等监听的实测结果，**不是原始 2995146472 的 unlisten 结果**。
证据：`117-callback-second-logpoint`、`callback-reload-bootstrap.json`、`callback-reload-final.json`、
`callback-reload-unlisten-outcomes.json`、`worker-kill-second-experiment.json`、`127-console-final`。

**缺陷 N01 / 仍需实验**：原生 warning 真实存在；已知拥有者包括目录和 Settings 事件，完整清理根因仍 pending。
下一次需在冷启动首个 realm 注册之前就保留断点，捕获实际复现 id 的 register → eventId → unregister →
native unlisten 成功/拒绝 → 迟到 event 顺序和 realm；当前 reload 未复现，不能用其他监听的成功结果代替。
`callback-condition2.txt` 保留数据无关的 condition（含 Channel end/index）。不要增加权限或猜测性修补 cleanup。

## N01 后续根因与原生复核（2026-10-07）

原生 baseline `ae74b4a6` 冷启动只 Open 一次 demo，Console warning counter 从 0 到 2；
System → Dark 后累计 5。第一个缺失 id **1769189937** 是 warm Editor 的目录监听（eventId 20），
另三份 Settings listener **3672820286 / 3727749332 / 527671649** 属于同一预热 child。
这四个 handler 不在 Owner callback Map，而 Owner 目录 handler 572214473 存在。
订阅 churn 的真实消费者测试反证和旧 production-adapter 的 red 回归，见
[阶段 3 follow-up](ui-audit-phase3-diagnosis-20261007.md#n01-后续根因与修复2026-10-07)。

ADR-0120 的同源 child IPC 到达 Owner，但旧 adapter 在 child 注册 callback。Host 于是把 child id
交付到 Owner，那里没有该 callback。修复让两个 application events 在 Owner 注册，通过 exact-child
bridge 转发；warm/bootstrap 也适用，每 Editor 最多五个，窗口关闭/晚到安装都恰好一次清理。
Child 解码、stores 与设置语义保留；没有 Tauri patch、warning suppression、Rust、wire 或权限改动。

证据位于主仓库 `target/ui-audit-evidence/native-followup-20261007/`；这不是上文初次验收目录。
两份默认 selection 的隔离 debug bundle 在 macOS 27.0.1 / arm64 使用 `open -n`，ad hoc 签名和
`codesign --verify --deep --strict` 通过；各自 `binding.json`、`build-overlay.json`、`native-build.log`
保存实际二进制与构建。所有输入 frontmost guarded、使用 AX，flow 前锁屏检查均为 0/1。
只有 demo synthetic 副本；独立 identifier/config，未碰所有者设置、vault、Keychain 或 AWS。

| bundle | 源 commit / identifier | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- | --- |
| Baseline | `ae74b4a6c62074e494bbf8c2c3977a5456e934d5` / `app.prisena.audit.churn.main.20261007` | `e956ce82d2a61c24d5704a75e179513eec29409b00728de6a1e288a396e46742` | `0dd9d85c9ffc7cb6b7d3813c6a5439c81c182ac8c611c2f35243c9a314b576c7` |
| Fix | `ed0ab174b5982ae9b3900a2dda331894d39baba8` / `app.prisena.audit.churn.fix.20261007` | `09d1546bca9eed7c579f8a104bafa42cc179b69b62098f17cd78b27009c39198` | `0dd9d85c9ffc7cb6b7d3813c6a5439c81c182ac8c611c2f35243c9a314b576c7` |

| 冷启动 flow 的累计 warning counter | 基线 | 修复后 |
| --- | ---: | ---: |
| Open 前 | 0 | 0 |
| Open demo 后 | 2 | 0 |
| System → Dark 后 | 5 | 0 |

Baseline：`n01-main/03-console-cold`、`09-baseline-console-after-open`、
`11-baseline-console-settings-dark` 保留 counter；`callback-after-open.json`、`callback-settings-dark.json`
保留受限 callback log 与事件归属。累计 5 条不是五个不同 id；AX 对重复行的合并不当作完整 Console 导出。
原始 child 注册早于断点安装，未伪称捕获其完整 register stack。

Fix：`n01-fix/03-fix-console-before-open`、`06-fix-console-after-open`、
`11-fix-console-settings-dark` 均没有 warning/counter；`event-registry-cold.json` 中两个目录和六个
Settings handler 全部存在于 Owner。第一轮 Inspector 探查误用内部 registry 字段造成一个 TypeError，
在 Open 前清除，当时 Tauri warning 为零；后续没有清 Console。Symbolic Breakpoint condition 初次设置
不完整导致一次调试暂停，已修正。实际 settings 广播、COUNT 成功和 Editor 交互在继续执行后完成。
`callback-settings-dark.json`、`callback-final.json` 没有达到 2,000 条 cap，保留实际回调交付和 native cleanup。

另启全新 Host PID 32184，重复相同 cold/Open/System → Dark 流程，期间不清 Console、无调试暂停，
仍是 **0 → 0 → 0**；`20-repeat-fix-cold-console`、`22-repeat-fix-console-after-open`、
`24-repeat-fix-console-settings-dark` 与 `callback-repeat-final.json` 是无第一轮设置干扰的对照。
Inspector 沿用已修正的条件断点，不改 Tauri；源码、bundle、签名后 hashes 与上一轮相同。

真实 COUNT 为 6,000；Run 移入 Editor 后 Dark 仍正常，Owner 切 Light 后 child 同步到 Light，
exact handle `job-handle-7f60fa80e06338047c22fe5279721371d17e` 不变；返回主窗口同时关闭该 Editor，
Console 仍无 missing-callback warning。`12-fix-count`、`14-fix-editor-dark`、
`15-fix-editor-light-forwarded`、`17-fix-editor-live-settings`、`18-fix-editor-returned`、
`19-fix-console-after-editor-close`。只关闭测试 Host 的窗口，Lead caffeinate PID 75257 保留。

本次没有重复 Worker SIGKILL 和 capture 全矩阵；前次 acceptance 保留它们的结果。
结论覆盖已定位的两个监听拥有者与本次真实交互，不保证所有潜在 Tauri cleanup race 都不存在。
自动化与清理状态见[台账](ui-audit-improvement-plan-20261007.md#n01-后续验证2026-10-07)。

## 阶段 4：指定交互通过

| Finding | 原生结果与证据 |
| --- | --- |
| F04 Generator | 1080×700、Panel 打开时，Light 的四个步骤可通过 Continue/Tab 到达；Dark 下 AX 展开和键盘聚焦末尾输入，步骤独立滚动，Generate 占真实高度。Format 输入 y418 / h29、Generate y491，未重叠；目录名聚焦也在 action 上方。Dark 的 Panel 隐藏时四步均可到达。`48-generator-minimum-panel-shown`、`50-generator-step2-panel-shown`–`54-generator-name-focus-above-launch`、`62-generator-format-last-input-dark-panel-shown`、`63-generator-destination-dark-panel-shown`、`64-generator-dark-panel-hidden-step1`–`step4`。实际 Tiny 0.001 生成八个 Parquet 输出、367 KiB；`65-generation-inapplicable-panel`、`67-generation-panel-hidden`。自动名保留时间戳跟随 Scale 是本构建的 F01 spot check；未重复阶段 1 的全矩阵。 |
| F05 到期与显式结束 | C06 60 秒 deadline 结束仅显示 Performance Ready 和礼貌状态，没有 modal；`47-deadline-recording-no-modal`、`56-deadline-ended-no-modal`。Help Stop 的 C01–C05、WebView Stop 的 `70-webview-stop-opens-preview`、Save Last 30 Seconds 的 `68-watch-save-opens-minimum-dark-preview` 都自动打开预览。C07 manifest 为 `watchingSnapshot`。`71-current-capture-save-canceled`、`72-current-capture-copied` 显示本 capture 的正确取消/复制提示。未补做 native jobsSettled / extensionLimit（已有自动化，不能将其计为本次原生通过）。 |
| F05 可读与滚动 | Light/Dark 最小窗口中阶段显示阅读标签及次要 wire 名。键盘焦点进入 Performance stage report，PageDown 只滚表格，header 与 Export/Copy/Discard 保持可见。`57-performance-minimum-deadline-preview`、`59-preview-report-focused`、`60-preview-report-scrolled`、`68-watch-save-opens-minimum-dark-preview`。部分 modal 的 WKWebView AX children 暂为空，用有界 Tab 查找真实聚焦元素并截图确认操作；这是自动化访问限制，未据此判定产品缺陷。 |
| F07 Run Result | 标题中可键盘操作的 Maximize Panel / Restore Panel Size 通过；context 隐藏/显示通过，并在 Run 8/9 切换后保留选择。Generation Tab 保留已请求的 Panel 尺寸，显示“当前 Tab 没有适用 Tool”及 Hide Panel，一次关闭成功，没有错误的投放邀请。`42-result-normal`–`46-result-context-restored`、`65-generation-inapplicable-panel`、`67-generation-panel-hidden`、`108-result-context-minimum-hidden`–`111-result-context-choice-returned`。 |
| F08 Settings | Opening & Resources 先显示 configured/effective capacity、last ACK use 和 Capacity applied；精确身份在展开详情中完整保留。1080×700 Dark 实际 Refresh 将 ACK **11 → 12**，entry `d4ff8c123209324d8fae0e1ef560c4b5`、epoch 2、cohort `query-cohort-0`、read revision 1、resource revision `settings-1`。`75-settings-resources-summary-dark-minimum`–`78-settings-details-scrolled-dark-minimum`、`settings-ack-values.txt`；Light 大窗口 `79-settings-summary-light-large`。第二次测试子 Worker 丢失后，`126-no-worker-resources-summary-dark-minimum` 显示 use/status unavailable，不假定为零；保留 Worker entry 与未应用 revision 说明。此时 Refresh 按钮仍 enabled，但未按下，故障后 Refresh 的实际结果未验证。 |

Run Result 的原生 AXTable frame（macOS points，不是 Retina 截图像素）如下；比较的是**同一构建的布局操作**，
不是重新测量阶段 4 改动前的旧构建。`result-geometry.json` 和对应 AX 树保留数值：

| 窗口 | 普通 Panel | 收起 context | 显式最大化 |
| --- | --- | --- | --- |
| 1440×920 | 1067×176 | 1314×176 | 1362×817 |
| 1080×700 | — | 954×176 | 1002×597 |

最大化恢复后高度回到 176，Panel 的 requested size 未自动改变。System 解析为 Light 的初始窗口及显式 Light/Dark
均有截图；本次不是重复 Browser Mock 的全部外观 × 尺寸 × Panel 组合矩阵。

## 阶段 5：真实 Plan 证据呈现通过，最小窗口有一项布局缺陷

- COUNT（Run 8）为真实 native evidence：6 算子 / 189 指标 / 127 序列；AggregateExec 节点 3
  **8 metrics omitted (limit 64)**，RepartitionExec 节点 4 **58 metrics omitted (limit 64)**。
  Map、Profile 和 Outline 的 Node Inspector 显示真实位置，warning 芯片可定位算子。
  `80-count-plans-native-light-large`、`82-count-map-light-large`、`84-count-profile-light-large`、
  `85-count-profile-aggregate-omitted8`、`86-count-profile-repartition-omitted58`、`88-count-node-inspector`。
- 三条保留 warning 合并成两组：Run 的概括句一条，指标截断句 **2 occurrences · Artifact, Projection ·
  2 affected operators**。原文展开仍为 `Operator metrics were truncated at 64 items per node.`，没有改写证据，
  `81-count-warnings-originals-expanded`。Raw 使用实际 executed plan，`83-count-raw-light-large`。
- Profile 默认先显示实际存在的 key metrics；本次可见 `output_rows`、`elapsed_compute`、`output_bytes`，
  多算子还有真实 spill 指标。其余指标可键盘展开：`87-count-profile-other-metrics-expanded`。
  固定候选顺序仍为 `output_rows`、`elapsed_compute`、`bytes_scanned`、`output_bytes`、`peak_mem_used`、
  `spill_count`、`spilled_bytes`；本次未见的 key 不声称已采集。
- 多算子 SQL 与阶段 2 Run 2 相同，在 Retry 后重新执行为 Run 9；返回三个 vendor，每个 trips 为 2,000。
  原生 evidence 为 **8 算子 / 432 指标 / 219 序列**（不是 headless 的 232 序列），六个实测遗漏为
  ProjectionExec 44、SortExec 44、AggregateExec 92、RepartitionExec 212、AggregateExec 116、RepartitionExec 58，
  对应节点 1–6，限额都为 64。warning 摘要保留三条 / 两组及六个真实算子，原文可展开。
  `94-multi-profile-native-dark-minimum`、`100-multi-map-light-large`、`101-multi-raw-light-large`、
  `102-multi-profile-light-large`、`103-multi-located-inspector`。
- COUNT 的 `89-count-sequences-incomplete` 和多算子的 `107-multi-sequences-no-relative-bars-minimum`
  显示 incomplete 的明确说明，Value 排序禁用，没有相对条；绝对值保持原样。Light 1440×920 与 Dark 1080×700
  检查 Map / Raw / Profile。最小窗口的可阅读复核显式隐藏 Panel：COUNT `90`–`92`，多算子 `104`–`107`。
  没有变更分页、虚拟化或证据预算。

**缺陷 N03 / 精确复现**：1080×700，Run 9 → Plans → Executed Physical Plan → Map，保持 requested 220 Panel
显示，展开“Operator metrics limited”组原文（Run 概括组仍折叠）。Map 整个 AX region 仅 **986×74 points**，
工具栏、路径与状态已占满，图面不可见；`96-multi-map-dark-minimum`。使用现有 Toggle Bottom Panel 后 Map region
变为 **986×298 points**，可滚动查看真实算子，`104-multi-map-dark-minimum-panel-hidden`。最小窗口同时保留这些
区域的呈现没有通过；隐藏 Panel 后的成功不能替代这一失败。遵守 ADR-0035，没有自动缩小 Panel，初次验收 PR 未修布局。

## 未验证、检查与清理

- 初次验收时 N01 根因 pending、N03 组合布局失败；后续 N03 修复见下文。N02 是预期 Host 策略。
  远程/vault/release 分发、开发 CSV、SF 1 压力、jobsSettled/extensionLimit 的原生流程不在本次通过项中。
- 初次验收 PR 只修改文档。实际隔离 native bundle 构建、签名校验通过；提交前检查文档事实/证据文件/相对链接及
  `git diff --check`。没有将之前阶段的测试计数冒充为初次验收 PR 新跑的 Rust/前端测试。
- 17:54:19 +0800，用检查 frontmost 后的 native ⌘Q 退出 PID 81712。`cleanup.json` 确认隔离 bundle 的
  Host/Worker 与证据目录 helper 均无残留；worker-owned caffeinate 未启动，Lead PID 75257 仍运行并保留，交由 Lead 停止。
  隔离配置、synthetic 数据和全部证据保留，供复核。worktree 清理不会删除主仓库证据目录。

## N03 后续修复与原生复核（2026-10-07）

根因是 fill 布局的 plan surface 使用可收缩 flex、没有高度下限；原生展开后 94.34375 px 高的警告区域
已足以压缩最小窗口的 artifact 图面，虽未达到其既有 128 px 上限。改为 focusable artifact 自身滚动，Map/Raw/Profile 保留
240 CSS px 下限；警告区域有名称、可聚焦、保持原有 128 px 上限，原文仍可键盘访问。
没有改变 Tool Dock 或 Panel 的 requested size。

证据在主仓库 `target/ui-audit-evidence/native-followup-20261007/`，不是上文初次验收目录。
两份默认 selection 的隔离 debug bundle 在 macOS 27.0.1 / arm64 运行，ad hoc 签名与严格验证通过，
用 `open -n` 启动；`n01-main/binding.json`、`n03/binding.json` 和各自的 `build-overlay.json`、
`native-build.log` 绑定源、签名后的实际 executable hash。未使用凭据或远程连接；只打开 demo 副本。

| 构建 | 源 commit / identifier | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- | --- |
| 修复前 | `ae74b4a6` / `app.prisena.audit.churn.main.20261007` | `e956ce82d2a61c24d5704a75e179513eec29409b00728de6a1e288a396e46742` | `0dd9d85c9ffc7cb6b7d3813c6a5439c81c182ac8c611c2f35243c9a314b576c7` |
| N03 修复 | `e0f3c1ed417812a4858fff81cdb3378283e88e72` / `app.prisena.audit.plans.height.20261007` | `d9a5644cf4d26c4f8b028b1a279ddb3e9014899513a91bae854591dce6a3b913` | `0dd9d85c9ffc7cb6b7d3813c6a5439c81c182ac8c611c2f35243c9a314b576c7` |

同一 demo、同一多算子 SQL（上文 Run 2），1080×700、Panel 220、Executed Physical Plan，
展开指标 warning 原文而 Run warning 折叠。原生 DevTools 测量单位为 CSS px / macOS points，非 Retina 像素：

| 测量 | 修复前 | 修复后 |
| --- | ---: | ---: |
| artifact 可见 / 内容高 | 197 / 197 | 197 / 363 |
| Map 全区高 | 73.65625 | 240 |
| 图面高 | 0 | 142 |
| Panel 高 | 220 | 220 |

原始失败再次复现：`n01-main/14-baseline-map-minimum-expanded`、`map-geometry-before.json`。
修复后 artifact 聚焦并 PageDown 即可看到实际算子；初始位置仍可因展开原文而需要滚动，不声称全部同时可见。
`n03/02-fixed-minimum-map-keyboard-scrolled`、`03-fixed-dark-minimum-map`、
`04-fixed-dark-minimum-raw`、`05-fixed-dark-minimum-profile`、`08-fixed-light-minimum-map`
及三个 `geometry-dark-minimum-*.json` 证明 Light/Dark、Map/Raw/Profile 可读，Panel 保留 220。
1440×920 的 Dark/Light `06`、`07` 保持无需 artifact 滚动；`geometry-dark-large-map.json` 的 Map 全区
为 323.65625、图面 225.65625、Panel 220。Browser Mock 的 12 张 Light/Dark × 两尺寸 × 三视图截图
仅证明呈现；在相同 browser 状态临时应用旧 flex 规则，1440×920 surface 修复前后都是 305 px
（`browser-large-before-after.json`），不冒充旧构建原生比较。

每个 flow 重新检查桌面解锁，所有按键前检查 frontmost，使用 AX 和独立 modifier 事件。
N03 Host PID 23007 / Worker 23305 在 18:32:25 +0800 正常退出；Lead caffeinate PID 75257 保留。
自动化检查与 review 结果见[台账的后续验证](ui-audit-improvement-plan-20261007.md#n03n02-后续验证2026-10-07)。
