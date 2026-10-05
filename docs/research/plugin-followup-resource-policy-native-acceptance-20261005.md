# 第5阶段 Worker Query 资源策略原生验收状态，2026-10-05

最新状态：20:46:26 CST的新配对尝试仍locked，全部WKWebView用例未运行。新source/SHA、spawned烟测与隔离见[本次复核记录](#596-复核后的新配对与桌面检查)。下面保留17:36的首次尝试。

**Blocked：本阶段没有运行 WKWebView 原生用例。** 2026-10-05 17:36:19.578971 CST 的一次只读 console 检查中，`IOConsoleLocked=Yes` 与 `CGSSessionScreenIsLocked=Yes`。没有启动本阶段 app、Vite1440、caffeinate 或 watcher，没有请求或改变权限、锁屏设置。#595、Phase3/4 已有原生通过不延伸到本阶段。自动真实 Host/release Worker 测量和浏览器布局证据独立列示，均不能替代原生。

## 17:36 历史未运行产物的精确绑定

- 干净构建源 `705fc62656e3ca52b5bb710fb794955b271bda52`，构建记录 UTC `2026-10-05T09:34:54.137321+00:00`，配置 `build-configs/parquet-development.json`。
- 独立 app `target/native-smoke-followup5-resources/Prisena Followup5 Resources Smoke.app`；identifier `app.prisena.followup5-resources-smoke-20261005`；预留开发端口1440。
- Host SHA-256 `d6b70d1e7748404bb3f266aa97dad6dcc05c2c9e6e92ce8f26c393cfa95783fd`；Worker SHA-256 `67895bf8c728d2111c3519d204502be0ceb11c5acf2636f3c618d1e0d47da300`。
- Worker buildId `9ad0b5b005401080`；protocol `prisena-worker-protocol-v3`；descriptor SHA-256 `eabb8193f8fc9d347815f8dfd78d3939047dedf00cb1be1db26c66fe12ee1681`。SHA、codesign、describe、otool 系统依赖检查完成，独立 app 不依赖被删除的构建缓存。describe 不是 GUI Startup/Hello 验收。
- 随后的代码提交 `11823e4db67b8410972579eda843324ff1d5a2ad` 只为两条 i18n 设置描述补上范围；Rust/wire/runtime 与配对编译源一致。`4de117e3`/`03d983c0` 仅修改 opt-in 测量 harness，不改变生产 Rust/wire。上述差异和之后 docs-only checkout 不改写编译源绑定。

## 本阶段仍需真实桌面验收

| 流程 | 本轮结果 |
| --- | --- |
| Startup/Hello/confinement，native picker Open，Preview、RowGroup/Chunk/Page | 未运行 |
| Settings null↔limited，target/effective/draining，Refresh 与每 producer/epoch 状态 | 未运行 |
| Query Run frozen cohort/caps/weight，Plans/Arrow/结果、旧 Run 不变 | 未运行 |
| 两个真正 owning Windows 与不同合法 Session 的 weighted 排队 | 未运行 |
| 资源错误/恢复、失败SQL保留旧Run、Query取消后恢复 | 未运行 |
| Generate SF0.01、DuckDB独立回读8文件、打开nation | 未运行 |
| SF1取消/生成中关窗，live staging清理、无部分发布、Host/Worker退出 | 未运行 |
| 新设置/Run卡片 native light/dark/minimum Window/焦点/滚动 | 未运行 |
| 原生日志、专用 Web Inspector 控制台 | 未运行 |

此前 #595 Inspector missing-callback 警告不在本阶段修复范围；本轮没有新的 native 日志可用于归因，不能写“没有该警告”。远程 S3、CSV/release app、多布局矩阵依旧单独验收。

## 独立的浏览器呈现证据

源 `11823e4d` 的 Browser Mock 在1441单独运行，设置新增行在 light/dark、1080×700 浏览器视口下可滚动访问，范围可见、键盘焦点存在，unknown 状态不假设零。浏览器不产生 live Worker 资源状态，未检验 draining/effective 的原生实际行为。

冻结资源卡片用 ignored 临时页加载真实录制的 rows/plan、显式 synthetic resource envelope，只看 light/dark 与560px模拟编辑区换行。页首明确标为 layout-only；不是新的 Run 或资源行为证据。浏览器控制台保留初次 favicon.ico 404，没有新的脚本错误。Mock主题恢复system，关闭任务页和Vite1441，共享浏览器/其他任务页未动。

## 证据与后续

原始锁屏记录、完整产物事实与日志在 worktree ignored `target/native-smoke-followup5-resources/`；本任务 gates/浏览器/测量/隔离证据在 `target/resource-evidence/`。证据不提交二进制。后续需在真实解锁桌面用本阶段配对 app 与明确 checkout 的 Vite1440 完成上表；不要把当前 blocked 表改写为曾经通过。


## 隔离与清理终态

2026-10-05 18:32:59.237326 CST核对：本任务app/Worker/Vite1440/1441均无进程/listener，caffeinate从未启动，Browser Mock任务页/Vite1441已关闭。正式app目录metadata与17:28:19 baseline完全相同；根normal debug Host/Worker和canonical SHA未变，根main仍ff2e7d311cc10c5e6c42968161dea8a4e548ecd2且clean。新paired二进制SHA未变，签名/describe复核通过。

磁盘25.435GiB可用。仅删除Lead明确授权的旧execution worktree `target/execution-build`可重建缓存，以及本任务已完成验证的`target/resources-build`；删除前核对非symlink/无使用进程/产物系统依赖独立，删除后重新SHA/签名/describe。旧execution-release/probes/app/callback/JSON/fixture/log/PR和其他worktree全部保留；本阶段release/probe/app/证据也保留。清理记录`cache-cleanup-{before,after}.json`、`own-cache-cleanup-{before,after}.json`、`review-isolation-before.json`、`isolation-after.json`均在本任务ignored evidence。没有改正式数据/凭据/vault/权限/持久锁屏设置。

## #596 复核后的新配对与桌面检查

本节是新的实际尝试；17:36历史locked尝试及其旧pair绑定保留，不计通过。新构建source `3ec7f7333b3a85e09664402009dc2e8dbdef8496`（clean），构建UTC `2026-10-05T12:45:14.267151+00:00`，配置 `build-configs/parquet-development.json`；独立app `target/native-smoke-followup5-resources-review/Prisena Followup5 Resources Review Smoke.app`，identifier `app.prisena.followup5-resources-review-smoke-20261005`，端口1442。

- Host SHA `a21a110bf393eb8eea7512ce6bc6093bc62e3a58abad7c2e4ba285c6bf597d84`。
- Worker SHA `f950a24125df898f46565e972910dcecb56bc658b075c0d113046156e81f7283`，buildId `b0d2367226dbfedd`，protocol `prisena-worker-protocol-v3`，describe SHA `43b103650160b1e7ffad499495c5f92c3de5a0027ff7d499916b5c7273c8f727`。
- 新pair的签名/SHA/describe/系统动态依赖核验通过，新Worker三条spawned烟测通过；不计GUI Startup/Hello、picker或Tauri Channel。scope修正影响catalog/build identity，不能沿用旧pair。最终docs-only提交不改变这次source绑定。

一次只读console检查 `2026-10-05T20:46:26.023755+08:00`，两个lock字段均Yes，实际未解锁。没有启动app/Vite1442/caffeinate/监视，没有修改持久锁屏或权限。上表全部流程（Settings target/effective/draining/Refresh、frozen Run、owning Window、错误/取消/恢复、Open/Preview/Page、Generate/DuckDB/staging、light/dark/min/focus、native/Inspector日志）仍**未运行**。没有新的native日志可判断callback警告；Host基线/自动测试/Browser Mock均独立，不替代。

复核修正的Browser Mock新观察源4ed3854f（生产同3ec）：实际SettingsWindow下键盘设置256并Restore，Refresh显示unknown；只有light/1200×1279浏览器视口证据，没有新的native主题/最小窗口声称。`review-browser-{facts,console}.json`、`review-browser-memory.jpg`保留；1443页面/Vite已清理，共享浏览器其他页未动。

2026-10-05T20:46:53.776645+08:00清理复核：正式app metadata与19:04:25前一致；root normal debug/canonical/代表性fixture SHA不变；root main ff2e7d31 clean。任务harness已shutdown/reap，new app/Worker没有启动残留，1440–1443无listener，caffeinate未启动；new pair SHA/签名不变。`review2-isolation-after.json`保存完整对照；本轮不删cache，旧native/#595/JSON/callback证据全保留。#596仍draft，需后续实际桌面native验收后由Lead作合入判断。
