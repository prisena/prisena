# 第5阶段实施：Worker Query 资源策略，2026-10-05

本阶段实施与限定范围原生验收已完成，Lead最终复核通过；交付由 [#596](https://github.com/prisena/prisena/pull/596) 承载，实际合入状态以PR为准。接续已合入 #595 的线程与窗口调度，实施 #594 §5.2 的 B2：每插件 Worker 的共享 Query 内存预留额度、执行额度，以及已有结果预留的可见边界。历史测量与验收不改。默认新增值均为 null，既有默认值、依赖和权限不变。跨模块的资源/cohort/归还契约由新 ADR-0169 记录。

## 所有权与效果

`workerJobs.queryMemoryMib` 为 null 或 256..65536 MiB；`workerJobs.queryExecutionUnits` 为 null 或 1..256。每 Query 的权重来自原生验证后冻结的 executorThreads，不能由 WebView 单独提交一个任意权重。超过 target 的新 Query 被明确拒绝，不 clamp。单位不是 CPU 配额或进程线程上界：k=1 的调用线程、k>1 的 worker 与 caller、nested blocking 512，以及准备/收尾分别计。

AssembledAdapter 持有一个 engine-free 共享账本，Query RuntimeEnv 包装已有 per-Query Greedy/Unbounded 池，SDK 不新增假句柄，Host/contract/common runtime 没有 DataFusion 依赖。wrapper 的外层事务锁串行单 Query 操作，local 与 shared 的内部锁不同时持有，账本锁不拿 runtime state 或发进度/I/O。consumer 按 ID 注册，split/new_empty 共享注册。

try_grow 同时满足 local/shared，shared 拒绝则回滚 local；grow 按 DataFusion 必须成功的契约真实计账，可能 overcommit。常规耗尽只影响申请 Query，算子可以 spill/retry；最终 ResourcesExhausted 使用类型而非字符串判别，不把此前一次拒绝推断为最终来源。源 fence/真实源错误仍优先。overcommit 暂停新的 Query admission/start，释放到合规范围会唤醒合法旧队列。容量不是 RSS 硬界，metadata/解码/Session retention/结果/allocator 均另算。

仅两项新值的实际变化触发 cohort barrier，包括上调及 null 转换。ACK 及时确认 target；effective 与 draining 分开。所有旧 nonterminal Query，包括 queued/credential/canceling，按旧 cohort 清理/完成，新 Query 暂拒，其他 class 和旧结果 claim 继续。最新 target 只有在最后旧 Query finalization/account closure 后，在 scheduler 锁内原子激活；纯 unclaimed 结果不阻塞。撤回到 effective 可解除 barrier，不改旧 Run；无关设置不触发。默认无 Query 时限，上调也可能长等。

Query 内保留 owning Window FIFO 与 B1 rotation。第一个不适配 head 固定取得当时 max(P−1,0) 个成功启动 bypass credits，新 Window 不续期；remote credential wait 算启动。credits 耗尽则等待 heavy 可适配，其他 class 继续。effective 激活/关闭、撤回及实际 concurrency 改变的 protection reset 有测试；pending target 保留旧 cohort 规则。

exact executed Arc 先收最终 metrics，随后释放 context/plan/stream/provider/guard，guard validate 在 Query runtime 内，runtime 同步 drop 后再返回。spawn_blocking 返回后 independent account check 在 prepare/finish 前检查零预留与零注册，cancel/error/panic 不跳过。实际 closure 在正常终态和许可归还前。非零、poison、under/overflow 为 account fault，保留可信计数并 fail epoch，不以耗尽错误继续或伪造归零。

## 设置、wire 与证据

Worker catalog 从20增至22；旧本地/portable 设置缺项缺省 null，无迁移写。Rust wire/schema、真实 Parquet/CSV Mock recording 由原命令生成/record；仅两个 Query frame 改变（实际 plan/metrics，包括 CSV 的 source 标签），不手改录制帧。Query Run wire JSON schema 为 v2；protobuf 仍为 protocol v3，但 descriptor/semantic/build identity 精确匹配，不能旧新互通。Run 只冻结有效 cohort/revision/caps/weight，实时 usage 在独立 ACK 中。Host 按 producer+exact epoch+revision+reading sequence 采纳，读失败/stopped 显示 unknown，Settings opening/Refresh 沿已有路径读取，不加 Job 轮询。Worker policy 的 applied revision 表示已经 ACK 最新 target，不表示这两项资源容量已经有效；资源状态单独报告 effective/target/draining。

最宽实际组合：settings 21458/24576 B；Run 27470/61440 B；Query Submit 59065/65536 B；Query+Generation full JobSnapshot 63149/65536 B；22-setting PolicyApply 695 B；实际 ACK 503 B；64-usage widest ResourceReport/Reply 13335/13373 B。预算常量未调松。结果池÷冻结预留只是在同质且无其它占用前提下的字节维度上界，不能当固定并发承诺。

## 判别性检查

真实 reservation 测试覆盖 local/shared 分别拒绝、shared 拒绝回滚、ID 注册/split、grow overcommit/shrink 唤醒；关闭 shared 保留默认行为。真实 DataFusion HashJoin plan Arc 在 stream/context 结束后仍持有 reservation，释放 Arc 后归零；真实 Host 合法两个 owning Windows/Sessions 的变异检查确认不安全 reservation 不能跨终态或许可归还。

临时变异证据留 ignored：单独绕过 independent check 的真实 Host 用例仍被 closure guard 保住，不称判红；prepare-hook 检查绕过即红；同时去掉两道检查，真实 HashJoin 持有 reservation 的 Host 用例红；去掉 shared 拒绝后的 local rollback，真实池断言 15 B vs 0 判红。恢复后全部绿，生产变异未提交。

runtime 测试还覆盖 resource-update/completion race 40 次、active/queued k4 grandfather 到 target1、latest target/撤回/null、unrelated settings、credential wait、cancel/owner close、pure-result 不阻塞、其他 class、fixed bounded bypass 和过量申请。Core 两 producer ACK/epoch/stopped/restart/same revision/late ACK；Bun 覆盖冻结资源、typed错误及 unknown。Query语义、源变更、generation claim/drain、空投影统计/exact-plan 既有 gates 保留。

## 初次自动检查与构建绑定

实现提交 `705fc62656e3ca52b5bb710fb794955b271bda52`；`11823e4d`仅补两条设置范围文案；最终干净测量代码提交 `03d983c0ce0f72c44c775f5890553b5171045bad`，另含test-only取消Session隔离/恢复、统一seen时间原点和actual spill metrics。初次交付随后为报告和owner docs；本次复核修正见末节。

- workspace fmt/tests/全all-targets Clippy `-D warnings`通过（workspace654 passed、0 failed、10 ignored；包含既有2条独立confinement检查，没有新integration target）。随后源复核补充account-start fail-closed/最新ACK/race用例，仅复跑所影响runtime/core及assembled all-capability Clippy：runtime92单测+2既有confinement passed、1 ignored，core112 passed。没有为未改模块重复整套检查。
- `default-worker:check`全部10种feature选择/格式conformance/check/tests/all-targets Clippy通过，574 passed、0 failed、69 ignored，数目包含重复选择，不作为唯一测试数。Parquet与开发CSV均校验，canonical文件未改。
- Bun build与1438 tests通过（19357断言）；最后两条范围文案另跑build与55条settings/Run tests通过。Wire/format-plugins/import/selection/default-worker/engine-free Host双MacOS目标/marks门禁均通过。
- Rust→wire生成、locked protobuf描述符、真实Parquet/CSV recorder完成。descriptor SHA `eabb8193f8fc9d347815f8dfd78d3939047dedf00cb1be1db26c66fe12ee1681`，semantics/scoped资源/Run revision同步；SDK通用Query engine设置仍为五项；Parquet profile另有filter pushdown，共六项，开发CSV为五项。protocol v3保留，exact build/descriptor admission不接受旧新混用。
- 两次test-only harness完善另跑fmt/Clippy；最终完整resource stage在干净03d983c0完成，最终release和新配对开发Worker各3条spawned烟测通过（Open/Document/Page/Preview/Query、Generate、loss/Retry/reap），没有GUI/Tauri Channel/native picker。
- 冷worktree第一次workspace编译因ignored icon尚未生成失败，依已有命令生成本任务icon后通过；首个全Bun用例抓到Run Summary出现两个deep collection，改用AccountFacts后全通过。变异失败、这些尝试及沙箱actool尝试留日志，不算通过。大型未优化测试链接器有`__eh_frame`提示、Vite有chunk-size提示，无新增Clippy warning。

完整事实、命令和日志在ignored `target/resource-evidence/`；生产依赖/lock/features、默认值、fixture、正式app、权限/CSP/vault未改。初次paired Host/Worker编译源705fc626（独立app identifier/1440），与最终代码之间只有文案和opt-in harness差异；[原生记录](plugin-followup-resource-policy-native-acceptance-20261005.md)保留完整SHA，不重标源码。

## 真实测量与交付边界

[测量记录](plugin-followup-resource-policy-measurements-20261005.md)绑定最终03d983c0、harness `65df5b335703569891893aff3382e74fe043ac919823386ed06b07193b4a1707`，release Worker SHA `949f73053d752ad84f308dfe28a190f464fed485a8d69beb8df048a8e8f2d71f`、buildId `9ad0b5b005401080`。

两个真实CPU Query、local/shared分别耗尽、共享Sort actual spill3次/294181416B、两Query共享压力、weighted三Window和旧k4→target1 cohort均形成；所有组终态后预留/units归零，无account fault。HashJoin开spill仍失败，grow overcommit本次真实样本未形成。单次/背景负载/缓存/ACK采样限制保留，不声称固定吞吐、取消、RSS或线程界限。

真实取消后同Session三次sourceChanged，重新Open后COUNT三次32768。reader读失败退休fence机制与观察一致，初次测量时没有重复旧compiled baseline，不以源码未变证明无回归；本次末节补充兼容旧Worker的真实对照；不把重新Open恢复称为同Session通过，也未扩大B2修复范围。首轮污染的取消/weighted/cohort样本保留且不计通过，后两轮独立文件保留。

初次17:36交付时，代码、自动检查、真实Worker测量和浏览器呈现证据已完成；**当次WKWebView原生验收blocked/全部未运行**。17:36:19 CST一次console检查两个lock字段为Yes，app/Vite1440/caffeinate未启动，无watcher。旧#595 pass不延伸。需Lead后续在实际解锁桌面验收；该次记录由Worker本地交付；Lead随后push并建立#596 draft，仍未合入。A2/RSSwatchdog/扫描磁盘预算/新默认值仍未做，已知callback警告不混入修复。



## 首轮隔离与清理终态

2026-10-05 18:32:59.237326 CST核对：本任务app/Worker/Vite1440/1441均无进程/listener，caffeinate从未启动，Browser Mock任务页/Vite1441已关闭。正式app目录metadata与17:28:19 baseline完全相同；根normal debug Host/Worker和canonical SHA未变，根main仍ff2e7d311cc10c5e6c42968161dea8a4e548ecd2且clean。新paired二进制SHA未变，签名/describe复核通过。

磁盘25.435GiB可用。仅删除Lead明确授权的旧execution worktree `target/execution-build`可重建缓存，以及本任务已完成验证的`target/resources-build`；删除前核对非symlink/无使用进程/产物系统依赖独立，删除后重新SHA/签名/describe。旧execution-release/probes/app/callback/JSON/fixture/log/PR和其他worktree全部保留；本阶段release/probe/app/证据也保留。清理记录`cache-cleanup-{before,after}.json`、`own-cache-cleanup-{before,after}.json`、`review-isolation-before.json`、`isolation-after.json`均在本任务ignored evidence。没有改正式数据/凭据/vault/权限/持久锁屏设置。

## #596 复核修正与本次交付

本次复核交付时 [#596](https://github.com/prisena/prisena/pull/596) 为独立draft，base main ff2e7d31，尚未合入。本地修正 `4ed3854f69a9896e9b69f5ca72dfb35b36d228f8`；补强测试 `3ec7f7333b3a85e09664402009dc2e8dbdef8496`。本节记录该次交付状态，前次测量/锁屏尝试与原始样本保留。

1. 两个新资源控件的权威Rust与离线目录scope只为QueryJobs，nextAdmission仍是独立生效时点；inspection-only/Generate-only真实设置目录和选择bundle均排除两个明确ID，22项持久化仍可完整往返。没有key whitelist或新选择框架，Query关闭时资源Refresh说明也不出现。
2. SettingsWindow的initial read、changes event、mutation reply、stale recovery及Refresh均进入同一 `createSettingsViewSource`。整体document revision不倒退；只在相同producer+entry+epoch比较readingSequence。Unavailable保留高水位，迟到旧请求/事件不能恢复已失效读数；不可比较的epoch/entry事件显示unknown，由更晚显式读取恢复。两个producer独立，窗口停止/重启丢弃旧生命周期回复与listener，状态表只保留当前producer槽位。未手写wire镜像/normalizer，未加轮询。
3. 受控真实应用入口测试先抓到晚到seq10覆盖已刷新seq12，以及Query-disabled目录泄漏；修复后7条source测试和30条settings测试通过（372断言）。同revision事件/修改乱序、whole revision、unknown、epoch/entry替换、双producer和退订listener均有判别检查。Host cache单测不充作React采纳竞态证据。

本次代码清洁提交 `3ec7f7333b3a85e09664402009dc2e8dbdef8496` 完整检查：fmt、workspace tests 655/0/10（passed/failed/ignored）、all-targets Clippy -D warnings；Bun build与1446 tests/19390断言；wire/format-plugins/import/selection、default-worker十种选择全matrix、engine-free Host双macOS目标、marks全部通过。default-worker重复选择累计 575/0/69，不是唯一测试数。生成write/check无tracked drift，锁/依赖/features未变。完整日志为 `target/resource-evidence/review2-gate-*.log` 与summary；首次受默认沙箱临时目录/loopback/actool限制的失败保留，未算通过，完整授权本地执行重跑后通过。

新的独立paired app由上述干净source构建（生产源码同4ed，3ec只加强测试），identifier `app.prisena.followup5-resources-review-smoke-20261005`，Vite1442；Host `a21a110bf393eb8eea7512ce6bc6093bc62e3a58abad7c2e4ba285c6bf597d84`、Worker `f950a24125df898f46565e972910dcecb56bc658b075c0d113046156e81f7283`、buildId `b0d2367226dbfedd`、protocol `prisena-worker-protocol-v3`、describe SHA `43b103650160b1e7ffad499495c5f92c3de5a0027ff7d499916b5c7273c8f727`。codesign/otool/describe/SHA及新paired Worker的3条实际spawned烟测通过；它们没有WKWebView/native picker。旧705fc626 app不替代。新scope改变目录/hash/build identity，Query v2 profile及wire字段不变，旧新不能混配。

[有界兼容基线对照](plugin-followup-resource-policy-cancel-baseline-20261005.md) 以相同fixture/SQL/partitions1、k1/2/4和Running后200ms分别使用旧Host/Worker与B2匹配Host/Worker：pre-B2、B2关闭及开启共享各3/3真实Canceled，随后同Session COUNT各3/3 sourceChanged；未取消控制与新Open COUNT共9/9正常。证明本症状已在B2前出现；具体reader失败尚未直接跟踪。#596不放松源Revision fence，不把重新Open叫同Session恢复；建议单独小followup补typed原因观察和真正文件变更反例。原03d983c0测量仍适用于资源engine/scheduler语义，本次只改catalog/UI采纳，不重跑整套性能探针、不把旧JSON重标新二进制。

20:46复核尝试的只读console检查 `2026-10-05T20:46:26.023755+08:00`：IOConsoleLocked=Yes、CGSSessionScreenIsLocked=Yes；**当次全部native NOT RUN**。app/Vite1442/caffeinate没有启动，没有watcher或再次解锁询问。Light/dark/minimum Window/focus/Inspector、多owning Windows与资源压力的native流程仍需真实可操作桌面。旧#595验收不能延伸，callback警告未归因且未混入修复。

本次Browser Mock仅检查新设置行/Refresh显示unknown、键盘修改256并Restore、实际mounted SettingsWindow；原始事实/截图/console保留，1443任务页/Vite已关闭。它不是native、live资源/cohort或取消验收。没有新的浏览器脚本错误，favicon404保留。

20:46复核清理的 `2026-10-05T20:46:53.776645+08:00` 隔离核对：正式app metadata与19:04:25前状态一致；根normal debug Host/Worker与canonical SHA不变，root main仍ff2e7d31且clean；代表性fixture SHA不变。无本任务app/Worker/harness进程、1440–1443 listener；caffeinate从未启动，新pair SHA/签名复核通过。剩余空间 17.253GiB；本轮复核没有再删除cache，旧app/release/probes/callback/JSON全部保留。`review2-isolation-{before,after}.json`、新pair事实/锁屏记录和浏览器清理证据均在ignored target。用户既有defaults/正式设置/vault/权限/CSP不变。


## #596 解锁后的真实原生交付

2026-10-05 21:06–21:45 CST，实际可操作桌面完成本阶段新pair的WKWebView主流程。[完整验收](plugin-followup-resource-policy-native-acceptance-20261005.md#actual-native-acceptance)绑定验收checkout `735c8de58e81c1c6b889be62e323ef0874f68d25` / clean build source `3ec7f7333b3a85e09664402009dc2e8dbdef8496`（仅docs差异），沿用review identifier/1442、Host a21a110b…、Worker f950a241…、build b0d2367226dbfedd。一次IOConsoleLocked=No检查后，真实AXWebArea和native picker/Open确认可操作，未建立watcher。17:36和20:46锁屏尝试保持未运行历史。

实际通过Open/Schema/RG7/note/Page1、全文件Preview三页、data6000及metadata12/窄列/全列Query、初始Plans/Arrow；k1/2/4 frozen cohort/caps/weight与回访旧Run；范围拒绝、null↔limited、explicit Refresh/unknown、target512MiB/1units与旧effective256MiB/4units、fresh running+queued两旧Query grandfather、transition新Query拒绝、drain后latest激活；slots2下不同拥有Window weight2占用/weight4等待及释放后启动；shared256MiB真实HashJoin耗尽后同SessionCOUNT2097152恢复、ACK reserved/units0；失败SQL保留Runs、hold取消恢复；light/dark/实际1080×700/focus/Tab及System恢复。SF0.01实际8输出经DuckDB1.4.4独立计数并原生打开nation25行/ALGERIA；SF1真实live staging后取消与生成中关窗均清理、无部分发布，最后Host/Worker退出。

原生CPU取消在AX动作前已完成，未形成Canceled；其同Session恢复仍未覆盖，兼容Host baseline的既有sourceChanged限制不改。专用Inspector未打开，不能判断callback警告是否出现。COUNT Plan显示Truncated/3 capture warnings，按实际保留。k2/k4/null-restored详细Plans/Arrow未逐一重开；三Window bounded bypass/竞态、credentials、perQuery单独耗尽/Sort spill/grow overcommit的native保证未延伸，自动和Host证据分开。一次UI sample和ACK不证明RSS/CPU硬界或全部公平保证。

21:46:01 CST结束核对：正式app metadata6项、root normaldebug/canonical/代表性与pressure SHA均不变，root main ff2e7d31 clean；所有本任务app/Worker/Vite1442/caffeinate已清，1442无listener/staging空，pair SHA/strict签名/describe不变。恢复isolated null/threads1/slots1/partitions0/System；成功输出和失败尝试留ignored `target/resource-evidence/native-unlocked-followup/`，剩余16.604GiB，本次未删cache。只更新验收文档，不重跑既有完整gates或性能探针。PR #596仍draft，Lead继续复核和remote操作；A2/RSSwatchdog/扫描磁盘预算/新默认值/callback修复均未做。


## #596 WebView console 门禁准备（22:00交付）

Lead接受并push9c4e57a1的scoped21:06–21:45原生证据后，要求按LOCAL_ACCEPTANCE item8补真实WebView Console，不能用关闭debug assertions的optimized Host或native stderr豁免。[新独立artifact/状态](plugin-followup-resource-policy-native-acceptance-20261005.md#inspector-console-gate)由clean9c4e57a1编译正常dev Host（opt0/debug0/assertions及overflow checks true），新console identifier/1444；Host29922222…，精确复用Worker f950a241…/build b0d2367226dbfedd。profiles差异、完整SHA/compiler/config与签名/system links另存；真实新dev-profile Host库describe/Hello/gRPC/shutdown通过，不是GUI证据。无tracked代码/feature/依赖/默认值变化，不重复全套gates/measurements。

21:54:37CST一次检查仍locked Yes/Yes，仅完成独立准备；app/Vite/caffeinate/Inspector均未启动，不watch/poll或再问解锁。实际Inspector Console与focused COUNT/失败/hold取消/资源Refresh/pressure恢复/k2-k4详细Plans及Arrow仍NOT RUN，console门禁pending。此前通过范围与CPU取消未形成/pre-B2 sourceChanged/callback未归因限制保留。22:00:19清理后无自身进程或1444listener，正式metadata/debug/fixtures与旧两B2apps不变，15.093GiB可用，cache与全部证据保留。#596尚未合入；待真实可操作桌面关闭此窄门禁后由Lead最终处理。


## #596 专用 Console 补验完成

2026-10-05所有者明确解锁后，一次22:01:46 IOConsoleLocked=No检查及真实AX/native picker确认桌面可操作。新console identifier/1444，clean Host source9c4e57a1、正常dev opt0/debug0/debug_assertions及overflow checks true、Host SHA299222228767d2832f42f3d5506d4c4965caab0bfb255a350cabcf2f7a491c94，原样Worker f950a241…/buildb0d2367226dbfedd（profile不同，完整绑定见[补验记录](plugin-followup-resource-policy-native-acceptance-20261005.md#focused-console-acceptance)）。实际22:05–22:19专用Inspector Console、空search/All/Errors/Warnings过滤器与正确窗口截图完成；Errors为空，32次四id missing-callback警告不静音、不归因、不宣称无害。COUNT6000、planning失败保留Run、hold取消后同SessionSELECT2、null↔256MiB/4units/Refresh、k2/k4实际Plans与Arrow、共享耗尽后同SessionCOUNT2097152/预留与units0、Restore1/null fresh Run及旧k4 frozen值保持均通过。Restore1详细页未重复，真实CPU取消未重试，其余既有缺口与兼容基线保持；此前整套原生/性能证据不重标、不重复。

22:19:09正式metadata/rootdebug/canonical/代表/pressure与新旧appSHA不变，root main clean，任务Host/Worker/Inspector/1444/caffeinate清空；14.883GiB，未删cache，raw证据在ignored `target/resource-evidence/native-console-followup/`。21:54锁屏与22:00仅准备历史保留。纯文档收尾不重跑自动门禁/probes；B2实施与限定原生验收包括LOCAL_ACCEPTANCE item8完成，Lead处理#596最终线上复核/合入；A2/RSSwatchdog/新默认值与callback/source-fence修复均未做。
