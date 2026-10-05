# 第5阶段线程与窗口调度：原生验收状态，2026-10-05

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
