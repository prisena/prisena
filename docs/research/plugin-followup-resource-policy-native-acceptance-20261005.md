# 第5阶段 Worker Query 资源策略原生验收状态，2026-10-05

最新状态：B2实施与本次限定范围的原生验收已完成。21:06–21:45 CST 的[主流程](#actual-native-acceptance)保留原配对身份；22:05–22:19 的[专用 Console 补验](#focused-console-acceptance)使用另一个正常 dev Host，关闭 LOCAL_ACCEPTANCE item8 门禁并补 k2/k4 详细 Plans/Arrow。Console Errors 为空，32次 missing-callback 警告原样保留且未归因；原生真实CPU取消未形成及其余明确缺口不改。#596交付给Lead作最终复核/合入，本文不宣称已经合入。17:36、20:46与21:54的锁屏尝试仍为历史未运行。

**17:36 历史尝试：Blocked，没有运行 WKWebView 原生用例。** 2026-10-05 17:36:19.578971 CST 的一次只读 console 检查中，`IOConsoleLocked=Yes` 与 `CGSSessionScreenIsLocked=Yes`。没有启动本阶段 app、Vite1440、caffeinate 或 watcher，没有请求或改变权限、锁屏设置。#595、Phase3/4 已有原生通过不延伸到本阶段。自动真实 Host/release Worker 测量和浏览器布局证据独立列示，均不能替代原生。

## 17:36 历史未运行产物的精确绑定

- 干净构建源 `705fc62656e3ca52b5bb710fb794955b271bda52`，构建记录 UTC `2026-10-05T09:34:54.137321+00:00`，配置 `build-configs/parquet-development.json`。
- 独立 app `target/native-smoke-followup5-resources/Prisena Followup5 Resources Smoke.app`；identifier `app.prisena.followup5-resources-smoke-20261005`；预留开发端口1440。
- Host SHA-256 `d6b70d1e7748404bb3f266aa97dad6dcc05c2c9e6e92ce8f26c393cfa95783fd`；Worker SHA-256 `67895bf8c728d2111c3519d204502be0ceb11c5acf2636f3c618d1e0d47da300`。
- Worker buildId `9ad0b5b005401080`；protocol `prisena-worker-protocol-v3`；descriptor SHA-256 `eabb8193f8fc9d347815f8dfd78d3939047dedf00cb1be1db26c66fe12ee1681`。SHA、codesign、describe、otool 系统依赖检查完成，独立 app 不依赖被删除的构建缓存。describe 不是 GUI Startup/Hello 验收。
- 随后的代码提交 `11823e4db67b8410972579eda843324ff1d5a2ad` 只为两条 i18n 设置描述补上范围；Rust/wire/runtime 与配对编译源一致。`4de117e3`/`03d983c0` 仅修改 opt-in 测量 harness，不改变生产 Rust/wire。上述差异和之后 docs-only checkout 不改写编译源绑定。

## 17:36 历史未运行清单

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

原始锁屏记录、完整产物事实与日志在 worktree ignored `target/native-smoke-followup5-resources/`；本任务 gates/浏览器/测量/隔离证据在 `target/resource-evidence/`。证据不提交二进制。当时仍需真实桌面验收；后续实际运行另见末节，未改写该次 blocked 表，也未使用这个旧 app 代替新配对。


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


## Actual native acceptance

本节是 #596 的新实际运行，不延伸 #595 或 Browser Mock。验收 checkout 为 clean `735c8de58e81c1c6b889be62e323ef0874f68d25`，分支 `claude/followup-5-resource-policy`；其与配对构建 source `3ec7f7333b3a85e09664402009dc2e8dbdef8496` 只有文档差异。没有重建或改变生产代码、设置目录、wire、默认值或依赖。

### 身份、时间与驱动

- 2026-10-05 `21:04:52.580451+08:00` 只读 console 检查一次：`IOConsoleLocked=No`，`CGSSessionScreenIsLocked` 字段未出现；不伪写两个字段均 No。随后 app activate、实际 AXWebArea、原生 Open 选择器及文件 Open 成功，确认桌面确实可操作。
- 使用上节同一个独立 app，identifier `app.prisena.followup5-resources-review-smoke-20261005`，Vite1442 从本 worktree 的 `build-configs/parquet-development.json` 启动。Host SHA `a21a110bf393eb8eea7512ce6bc6093bc62e3a58abad7c2e4ba285c6bf597d84`；Worker SHA `f950a24125df898f46565e972910dcecb56bc658b075c0d113046156e81f7283`；buildId `b0d2367226dbfedd`；protocol v3；describe SHA `43b103650160b1e7ffad499495c5f92c3de5a0027ff7d499916b5c7273c8f727`。启动前/结束后 SHA、strict codesign 和 describe 一致，使用已核验的独立系统库链接产物。
- batch1 Host68236，`21:06:01.939718` 启动；真实两个 owning Windows 使用 CG6055/6221。关闭后 batch2 同 pair Host82154，仅新窗口重新核验主题、最小尺寸、恢复默认、生成。全部驱动动作时间 `21:06:09.236129`–`21:45:25.934538`；最终隔离核对 `21:46:01.035310`，均 CST。
- 使用现有 Accessibility/HID 驱动的任务内副本：AX press/focus、原生菜单/选择器、实际键盘输入与截图。没有 JS 注入、权限绕过或 Browser Mock 替代。WKWebView 的 AX 坐标有时与窗口原点不一致，驱动只调整点击坐标；两窗口截图按实际 CG id 匹配。第二 batch 单窗口的 light/dark 截图重新检查，避免把另一窗口图片当作对应页面证据。
- 全部原始动作、AX、截图、日志、清理/回读在 ignored `target/resource-evidence/native-unlocked-followup/`。以下证据名相对于这个目录；`.ax.txt` 与相应 PNG 保留。部分失败尝试的文件名是原拟定用例名，以实际 AX/动作结果为准。

### 实际用例结果

| 用例 | 实际结果与证据 |
| --- | --- |
| Startup/Hello/guarded | Host native log 描述正确 build/parquet Worker；真实状态栏为 Worker ready、guarded。已运行 Open/Query/Generate，未重复 OS 拒绝探针；独立 spawned confinement 检查另列。`startup`、`batch2-startup`、两批 `host.stderr.log`。 |
| 原生选择器与 inspection | canonical demo 6000行、12 Row Groups、15叶子列；Schema→Row Group #7→note Chunk→Page #1，Page detail 显示实际 Data V2/encoded prefix。`demo-open`、`schema`、`row-group-7-real`、`note-chunk`、`page-1-detail`。 |
| Preview | 全文件窗口 0–49、50–99、100–149 of6000，`file-preview-0-49`、`file-preview-real-50-99`、`file-preview-real-100-149`；Page 内另见0–49/50–99/100–127 of128，不冒充全文件第三页。 |
| data/metadata Query | data COUNT=6000；metadata `COUNT(*) FROM row_groups`=12，实际 Raw physical plan 包含常量12和 `PlaceholderRowExec`；窄列 `row_group,num_rows`=12×2，`SELECT * FROM row_groups`=12×10。`data-count-real`、`metadata-count-plan`、`metadata-narrow`、`metadata-all`。 |
| Plans/Arrow | COUNT 的4个实际 engine-native artifacts、Raw physical/metrics和1个 Arrow batch均打开。Profile 如实显示 Truncated、3 capture warnings、189 metric observations/127 sequences，不宣称完整或无警告。`data-count-plans`、`data-count-raw-plan`、`data-count-arrow`。nation另打开实际 Plans。 |
| k1→2→4及冻结证据 | 默认 Run weight1/Unlimited；实际 k2/k4 COUNT均6000，Run为256MiB/4units，weight分别2/4，cohort2，effective revisions分别settings3/settings4。回访旧 default Run仍cohort0/Unlimited/weight1。`run-k2-limited`、`run-k4-limited`、`old-run-after-limits`。k2/k4的Summary显示4 Plans/1 Arrow，但没有逐一重开这些详细页。 |
| 设置范围/null/Refresh | 实际 units0/257 与 memory255/65537被范围校验拒绝；合法256MiB/4units生效。显式 Refresh显示 producer/entry/epoch、ACK序号及 target/effective。新 Host 尚未Open时 unavailable/no zero assumed，不伪填0。`units-invalid-real`、`memory-invalid-real`、`native-*-upper-invalid`、`batch2-resource-status-before-open`。 |
| cohort drain/grandfather | A fresh holdRunning(k1)，另一实际 owning Window B 的合法不同Session k4 queued。旧effective settings14:256MiB/4units；最新target settings16:512MiB/1units。ACK51显示2个accepted旧Query draining，新Query暂停。取消A后旧B真正Running，占4units（ACK53），未被新target1卡死；取消B后 ACK56最新target/effective一致，reserved/units0。`grandfather-a-running`、`grandfather-b-queued-k4`、`grandfather-draining-two`、`grandfather-b-started-old-k4`、`grandfather-drained-zero`。 |
| transition拒绝/其它class | draining期间原生Open pressure Session可完成，该Session新Query被明确拒绝“Worker is draining accepted Queries…”。`pressure-transition-submit`。这是实际拒绝；较早同名 `new-query-refused-transition` 在hold超时后成功，不计拒绝证据。 |
| weighted两个owner | query slots2、execution capacity4；A weight2占用，B weight4 queued，容量尚不足；A取消后B进入Running，占4units。两个是File→New Window的独立拥有窗口，非detached Editor。`weighted-units2-before-release` ACK74、`weighted-units4-after-release` ACK77。单个样本不证明全部bypass/starvation/race保证。 |
| SQL失败/hold取消恢复 | 真实missing_column planning失败保留旧Runs；实际hold取消后同Session COUNT成功，代表文件32768、压力文件2097152，Worker仍ready。`failed-sql-retains-runs`、`hold-cancel-same-session-recovery`、`pressure-hold-cancel-recovery`。hold是确定性生命周期用例，不用于性能数字。 |
| 普通共享资源耗尽与同Session恢复 | 实际pressure HashJoin，k2/partitions1、local memory null、shared256MiB、units4，出现专用安全资源耗尽文案（typed ResourcesExhausted呈现路径）；随后不reOpen、同Session COUNT=2097152成功。Refresh ACK84 reserved0/units0，peak显示255MiB。`native-shared-exhaustion-terminal`、`native-shared-exhaustion-same-session-count`、`pressure-settled-zero`。这些是ACK样本和UI观察，不是RSS/CPU上界或精确峰值证明。 |
| 恢复默认/旧Run保持 | queryConcurrency1、executorThreads1、targetPartitions0；新资源两项用Restore回到null。ACK settings33 target/effective Unlimited、reserved/units0；新COUNT Run Unlimited，旧batch2 limited Run仍256MiB/4units、cohort1/settings30/weight1。`restored-query-slots1`、`restored-partitions0`、`native-null-restored-zero`、`native-restored-unlimited-run`、`batch2-old-limits-after-null`。 |
| native light/dark/minimum/focus | 实际AX请求/窗口1080×700；新设置行、冻结Run卡片在light/dark可见、滚动可达，数字输入可键盘操作，有可见focus，Tab移到Restore。`batch2-light-min-run`、`batch2-light-min-memory-focus`、`batch2-dark-min-units-focus`、`batch2-dark-min-keyboard-tab`、`batch2-dark-min-run`。最后恢复1440×920和System，`appearance-system-restored`。 |
| Generate SF0.01/独立回读/nation | 实际native选择任务输出父目录，Generate8 outputs完成；DuckDB1.4.4独立计数见下文。native picker打开nation，Query25行4列/首行ALGERIA，实际Plans已打开。`native-sf001-*`、`sf001-duckdb-readback.json`、`native-nation-open`、`native-nation-query`、`nation-plans`。 |
| SF1取消 | `b2-native-sf1-cancel2` 真正Generating且有live staging，多表实际输出后原生Cancel generation；UI Canceled、Published not started。`native-sf1-cancel2-live-staging.json`（21:44:42.930891）、`native-sf1-cancel2-terminal`、after-staging（21:44:44.709285）显示staging空、目标未发布。 |
| SF1生成中关窗 | `b2-native-sf1-close` 真正Generating且live staging，实际close owning最后Window；21:45:27.942191 staging空且未发布，Host/Worker随后退出。`native-sf1-close-live-staging.json`、`native-sf1-close-started`、`native-sf1-close-after-staging.json`、最终进程对照。 |

独立DuckDB读取实际8个文件：customer1500、lineitem60175、nation25、orders15000、part2000、partsupp8000、region5、supplier100；nation `n_nationkey=0,n_name=ALGERIA`。回读时间 `21:39:36.301233`，完整每文件SHA/大小/count在JSON，成功样本保留 `generated/b2-native-sf001/parquet/`。

资源压力使用本任务既有独立 fixture `target/resource-evidence/fixtures/reservation-pressure.parquet`，2097152行/id+payload，SHA `a013e1aac27fac58d5e52f12f97855a8071ff21b2425c28a6955856a53ec8ef1`。SQL为 `SELECT SUM(LENGTH(a.payload)+LENGTH(b.payload)) AS n FROM data a JOIN data b ON a.id=b.id;`。canonical和代表性fixture没有改。

### 缺口、警告与失败尝试

真实CPU mod4 join尝试观察到Running，但在AX Cancel query动作到达前已完成，或驱动的Running匹配断言被重复状态文本触发；**没有形成原生CPU Canceled**。名为 `native-cpu-canceled-same-session-count` 的文件不能据名字视作取消后恢复。停止有界尝试，没有用hold性能替代；原生真实CPU取消及其同Session恢复仍未覆盖。[兼容Host基线](plugin-followup-resource-policy-cancel-baseline-20261005.md) 已证明CPU取消→sameSession sourceChanged在pre-B2存在，是另一路证据；新Open是不同Session，不改写为同Session恢复。本轮shared资源耗尽后同Session成功和hold取消成功不消除这一已知限制。

没有逐一重开 k2/k4/null-restored Run 的 Plans/Arrow详细页；初始default COUNT两页及nation Plans已实际打开。未形成原生三Window fixed-bypass credits/饥饿/竞态、非terminal target撤回、credentials、分别perQuery耗尽、成功Sort spill或grow overcommit；这些自动/Host测试独立标示，不能从本次两Window或ACK推导全部保证。CSV、远程S3、release/distribution、Worker丢失Retry、多布局矩阵不在本次scope。

专用 Web Inspector：两次实际 Cmd+Option+I 尝试未打开Inspector/Console，AX只见本app窗口，故控制台检查**未运行**。pair构建 facts 指定 `CARGO_PROFILE_DEV_DEBUG_ASSERTIONS=false`，Tauri未启用devtools feature；锁定wry0.55.1缺省devtools受debug_assertions控制（`src/lib.rs:834–837`），与本次不可打开相符。不为此更改feature、权限或重新构建。没有把native stderr或AX截图称为Inspector控制台。

两批native stderr均保留正确Worker描述启动行，无额外native错误行；stdout为空。Query资源/SQL错误和3条plan capture warnings按实际呈现保留。没有专用控制台证据，**不能判定#595 missing-callback警告不存在或归因**，也未静音或修复它。

部分初始设置键盘尝试仅改了Search焦点未提交；更早hold在第二窗口操作前已到120s测试上限、某页跳转点到Schema、某Preview标签仍0–49、Picker模态挡住SQL输入，均按实际结果保留。后续明确fresh hold/精确SQL回显/真实range补查才计通过。第一次SF1取消按钮误用Cancel而非Cancel generation，批次已完成，`b2-native-sf1-cancel`是完整成功输出，**不是取消用例**；样本和 `sf1-first-cancel-not-formed` 原样保留。正确取消另用cancel2独立路径，没有删历史或手工清理来冒充Worker drain。

### 本次隔离与清理

`isolation-before.json`（21:05:26.743435）与 `isolation-after.json`（21:46:01.035310）比较正式 `app.prisena.desktop` 目录6个metadata项完全一致，未读取凭据内容、未动vault/设置/权限/CSP。root main仍 `ff2e7d311cc10c5e6c42968161dea8a4e548ecd2` clean；normal debug Host SHA `fc4dc57a09f8ee3baa17a326f40326088a69e6b1897e79f1b6c292fc97bdf791`、Worker SHA `e0c831ae013253bc73f47fa0414d1f65ada5f6d91afaa85699df3625aed96a1e`、canonical SHA `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`、代表性fixture SHA `d0c4c7c67e0ed02a733239ba5644ccd0bbc537a92d93fb64b113d708a32386f9` 前后不变，压力fixtureSHA也不变。

batch1关闭、batch2最后Window关闭后Host/Worker无残留；本任务Vite1442与两个临时caffeinate均停止，1442无listener，staging空、两个真正cancel/close目标均未发布。没有watcher、持久系统设置修改或本轮cache删除。成功样本、失败尝试、所有AX/日志/JSON/配对app/旧历史均保留ignored；剩余16.604GiB。此次只回填文档，自动门禁/性能测量不重复运行。#596仍draft，Lead复核后处理push/线上正文/合入。


## Inspector console gate

本节为22:00准备时的历史状态；随后实际执行结果见[补验](#focused-console-acceptance)。

Lead已接受21:06–21:45的scoped原生主流程并push `9c4e57a1dddfff6f5b4e3e758c9d1cb1a33928f4`；#596仍未合入。LOCAL_ACCEPTANCE item8要求真实检查WebView与native console/logs，之前optimized Host关闭debug assertions导致专用Inspector不可用，不能据native stderr豁免。本节仅准备独立development Host；**实际Inspector可用性、Console面板及全部focused新增用例NOT RUN，门禁仍待关闭**。

- 一次只读console检查 `2026-10-05T21:54:37.266092+08:00`：IOConsoleLocked=Yes、CGSSessionScreenIsLocked=Yes。没有启动app/Vite1444/caffeinate/Inspector，没有watcher、重复检查、解锁询问、持久设置或权限改动。锁屏不影响独立构建准备。
- 新 clean Host source `9c4e57a1dddfff6f5b4e3e758c9d1cb1a33928f4`（与原3ec生产源码相同，只有docs差异），构建UTC `2026-10-05T13:58:50.198911+00:00`。独立 `target/native-smoke-followup5-resources-console/Prisena Followup5 Resources Console Smoke.app`，identifier `app.prisena.followup5-resources-console-smoke-20261005`，预留Vite1444，仍 `build-configs/parquet-development.json`。不覆盖任何旧app或SHA。
- 编译器rustc1.98.1 commit `48a229ceaefd4985c50990b14116b6d856af0985`、LLVM22.1.8、aarch64-apple-darwin；Cargo1.98.1。支持的Cargo dev profile环境：opt-level0、DEBUG0、DEBUG_ASSERTIONS=true、OVERFLOW_CHECKS=true、jobs2、INCREMENTAL0，独立cache `target/resources-console-host`。`cargo build -p prisena --bin prisena --locked -v`及完整compiler/profile保留于新artifact `build-facts.json`/`build-0.log`。Host、Host库、Tauri/Wry五条实际compile命令摘于 `host-profile-proof.log`，相关dev依赖同样开启debug assertions；没有修改trackedfeatures/dependencies/lock/CSP/权限。
- 新Host SHA `299222228767d2832f42f3d5506d4c4965caab0bfb255a350cabcf2f7a491c94`。**Worker原样复用**旧review app嵌入的 `f950a24125df898f46565e972910dcecb56bc658b075c0d113046156e81f7283`（build source `3ec7f7333b3a85e09664402009dc2e8dbdef8496`），其原profile为dev opt3/debug0/debug_assertions=false/overflow_checks=false。Host与Worker本次profile不同，如实披露；性能/原生旧样本不重标。
- strict codesign通过，otool仅系统库，新app不依赖cache中的动态库；Worker `--describe`完整输出SHA `43b103650160b1e7ffad499495c5f92c3de5a0027ff7d499916b5c7273c8f727`、buildId `b0d2367226dbfedd`、protocol v3。BUILD_ID按合同源码内容生成，不含Cargo profile；Host/Worker生产合同/catalog源码一致。未加devtools feature，正常Wry/Tauri debug cfg支持Inspector，但**实际窗口仍需后续打开检验**。
- 新dev编译的真实Host库独立小admission helper，于21:59:27完成exact Worker describe/Hello/gRPC Ready/epoch和shutdown，exit0；没有Job或GUI。这是artifact匹配的真实Host路径证据，不是WebView console或Query结果证据。helper source、compile/run logs、Host rlib/harness完整SHA在 ignored `target/resource-evidence/native-console-followup/admission-{facts,compile,run}.*`，不增加integration target。

未运行的focused清单：实际专用Inspector Console/all-level filter与正确Window截图；demo COUNT、planning失败保留Run、hold取消后同Session SELECT2；资源null→256MiB/4units→null/Refresh/frozen证据及快速pressure耗尽恢复；k2/k4各Run的实际Plans与Arrow详细页，Restore1 fresh Run；Settings mount/unmount/Refresh与Query terminal/result期间精确Console errors/warnings/counts。已经接受的inspection/Generate/twoWindow/staging全流程不重跑，真实CPU短计划取消不再尝试。callback警告若出现需同时记录实际终态/结果；当前未打开Console，不能判断是否出现或因果，更不能静音。

本次清理核对 `2026-10-05T22:00:19.597390+08:00`：独立admission helper已shutdown/reap；无本任务app/Worker进程，1444无listener，caffeinate/Inspector未启动。正式app metadata、root normaldebug/canonical/代表与压力fixture SHA均同21:55:45 baseline；root main ff2e7d31 clean。两份旧B2 app完整SHA与各自facts一致，新appSHA/签名/describe已核验；未删cache/历史证据，剩余15.093GiB。`native-console-followup/isolation-{before,after}.json`、console-state和未运行focused清单保留。只补docs，未重跑全套gates/probes。#596 implementation与此前scoped acceptance保持，**22:00准备时唯一额外native console门禁仍pending**，Lead后续在实际可操作桌面续派，不能据此次准备宣称全部native已通过或已合入。


## Focused console acceptance

2026-10-05，收到所有者“已经解锁”后，一次新的只读检查 `22:01:46.868737+08:00` 显示 IOConsoleLocked=No、CG lock字段未出现。实际AXWebArea、原生picker与Open成功确认桌面可操作，未建立watcher。验收checkout `9c4e57a1dddfff6f5b4e3e758c9d1cb1a33928f4`，运行时只有本次验收docs在编辑；生产源码与上节clean构建以及 `3ec7f7333b3a85e09664402009dc2e8dbdef8496` 一致。

实际使用上节独立console app：identifier `app.prisena.followup5-resources-console-smoke-20261005`、Vite1444，Host SHA `299222228767d2832f42f3d5506d4c4965caab0bfb255a350cabcf2f7a491c94`，原样Worker SHA `f950a24125df898f46565e972910dcecb56bc658b075c0d113046156e81f7283`，buildId `b0d2367226dbfedd`、protocol v3、describe SHA `43b103650160b1e7ffad499495c5f92c3de5a0027ff7d499916b5c7273c8f727`。Host正常dev opt0/debug0/debug_assertions=true/overflow_checks=true，Worker保留dev opt3/debug0/assertions=false/overflow=false；profile差异不扩展旧性能证据。没有feature、依赖、权限或CSP改动。

正常bundle启动 `22:05:07.357529+08:00`，Host12076，主Window CG6989；专用Inspector实际打开并detach为 CG7013，标题 `Web Inspector — 127.0.0.1`，Console记录“opened at10:08:30PM”。AX和截图明确选择Console及All/Errors/Warnings，search为空，没有Clear log、JS注入或Browser Mock。后续Query、Settings多次mount/unmount/修改/显式Refresh均在Inspector存在期间完成。原始证据在 ignored `target/resource-evidence/native-console-followup/`；下面名字指该目录的AX与PNG。

| Focused流程 | 实际结果与证据 |
| --- | --- |
| Startup/picker/COUNT | 精确Worker native描述、状态栏ready/guarded，原生picker Open canonical；COUNT6000完成。`demo-open`、`count-before-inspector`、`count-with-console`。 |
| 失败/取消/同Session恢复 | `SELECT missing_column FROM data;` 返回queryPlanningFailed，既有COUNT Runs保留。fresh `/* prisena-test:hold */ SELECT 1;` 真正Running后Cancel query→Query canceled；同Session `SELECT 2 AS n;` 成功2。`planning-failure-with-console`、`hold-with-console[-canceled]`、`hold-followup-select2`。未拿hold作性能数字。 |
| null→limits/Refresh | 高级资源控件实际设置256MiB/4units；ACK reading11/settings3的target与effective一致，reserved0/units0。producer/entry/epoch与读取语义按UI保留。`console-limits-applied-refresh`；初始hidden高级行的失败定位尝试不计提交成功。 |
| k2实际Plans/Arrow | COUNT6000、weight2、cohort0/settings1、Unlimited；打开真实Executed Physical Plan及Arrow批次。`console-query-k2`、`console-k2-plans`、`console-k2-arrow`。4 artifacts、1 output/retained batch，Profile仍有Truncated/3 capture warnings。 |
| k4实际Plans/Arrow | COUNT6000、weight4、cohort2/settings4、256MiB/4units；真实Plans与Arrow详细页均打开。`console-query-k4-limited`、`console-k4-plans`、`console-k4-arrow`。这些是新Run，不把旧21:06批次Summary改写为曾打开详细页。 |
| 真实共享耗尽/恢复 | native picker打开同一任务pressure fixture，k2/partitions1/local null/shared256/units4运行既有HashJoin SQL，专用安全资源耗尽提示出现；同Session、不reOpen COUNT2097152成功。Refresh ACK20/settings6显示reserved0、peak255MiB、units0。`console-pressure-open`、`console-shared-exhaustion`、`console-exhaustion-followup-count`、`console-exhaustion-settled-real-refresh`。这是UI/ACK样本，非RSS/硬峰值上界。 |
| 恢复默认/旧Run冻结 | 键盘清空资源两值为null、executorThreads1/partitions0；ACK25/settings10 target/effective Unlimited、reserved0/units0。fresh demo COUNT6000，cohort4/settings10/weight1；回访旧k4 Run仍cohort2/settings4/256MiB/4units/weight4。`console-restored-null-refresh`、`console-restore1-fresh-run`、`console-old-k4-after-null`。slots1/System始终未改。Restore1详细页未重复打开，保留这个可选缺口。 |
| 专用Console与native日志 | `console-real-initial-{all,errors,warnings}`、`console-after-query-{errors,warnings}`、`console-final-{all,errors,warnings}` 均为实际Inspector CG7013，最终Errors面板为空；32次callback警告见下文。native `host.stderr.log`独立只含预期Worker described行、stdout为空。 |

最终Console样本 `22:18:44.783609+08:00` 工具栏计数32。AX保留31条warning消息行，首条group badge2：callback id `2386064161` ×2，`497670937` ×10、`2919159784` ×10、`1735273580` ×10。原文 `[TAURI] Couldn't find callback id … This might happen when the app is reloaded while Rust is running an asynchronous operation.`，source `runCallback — user-script:5:286:20`。初始Inspector为第一id×2；后续Settings与Query期间出现另外三id循环，只有时间相邻证据，未关联具体callback类别或推断根因。完成Query的Run/results、失败终态、hold取消与资源耗尽后恢复均已实际观察；此范围没有观察到终态/结果丢失，但这不能证明警告在所有路径无害。没有静音、修复或把Console检查写成warning-free。#595未归因分析仍独立保留。

原生真实CPU取消不重试；兼容Host基线与此前native未形成边界保持。此补验不重复已接受的inspection/Generate/twoWindow/staging/主题矩阵，旧21:06–21:45配对继续独立有效；三Window bounded bypass/races、credentials、perQuery独立耗尽/Sort spill/grow overcommit、CSV/远程/release等仍未在本次native覆盖。未重跑完整gates/probes或性能测量。

驱动失败原样保留：直接启动binary的初次AX无法正常聚焦，关闭后用标准bundle open恢复；Inspector初次filter坐标误点到Sources的截图不计Console证据；初次快速键盘漏字在精确SQL回显断言前被拒绝，未提交。随后实际mouse focus/较慢输入、完整SQL回显校验、正确CG id与过滤器截图才计通过。高级设置在每次mount默认折叠，未展开时控件定位/Refresh失败不计实际修改，随后明确展开后通过。以上都不作为产品缺陷归因，也不覆盖原始失败文件。

`22:19:05.454923+08:00` 已关闭Inspector与最后owning Window，Host/Worker正常退出；Vite1444与临时caffeinate停止。最终 `22:19:09.122441+08:00` 的 `native-isolation-after.json` 对21:55:45 baseline：正式app metadata6项、root normaldebug/canonical/代表性与pressure SHA不变，root main ff2e7d31 clean、任务进程和1444listener为空；两旧B2app与新pair SHA均不变，strict codesign/describe最终复核通过。无staging新任务、cache删除、权限/持久锁屏改动，全部raw日志/截图/成功与失败尝试保留；剩余14.883GiB。历史22:00准备清理快照 `isolation-after.json` 没有覆盖。`focused-console-facts.json`保存计数/身份/证据摘要。

B2实施与此次限定范围的原生验收（包括LOCAL_ACCEPTANCE item8）完成，以上警告与缺口继续公开保留，供Lead对#596作最终复核和合入；不预先宣称已合入。
