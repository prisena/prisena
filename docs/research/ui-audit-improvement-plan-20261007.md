# 原生巡检改进计划，2026-10-07

依据：[原生页面与可观测性巡检](ui-observability-audit-20261007.md)（测试源 `847ea2e3`，本地证据在忽略目录
`target/ui-audit-20261007/`）。本文是执行台账，记录各阶段的范围、完成条件与状态；它不是验收记录。
阶段顺序沿用巡检报告的建议：先修 F01、F09、F10、F02、F03，同时诊断回调 warning 和故障后的录制缺口，
最后处理小窗口布局与信息密度。

## 基线与协作

- 基线：`aee96254`（#608）。
- 每阶段一个 PR，分支名 `claude/ui-audit-<阶段>`；由 Orca Worker 实现，Lead 复核后直接 squash 合入 `main`，
  无需逐 PR 再次确认（所有者 2026-10-07 确认）。
- 合入后回填 PR 号与提交。

## 原则

- 每项修复都要有可重复的复核步骤（照搬报告“复核”一节），并补自动化测试：Bun 测试覆盖前端状态与呈现，
  Rust 单测覆盖 Host/Query 侧的改动。
- 遵守 `AGENTS.md`：静态文案进 `src/i18n/` 的类型化目录；证据（SQL、计划、指标、warning、引擎诊断）原样展示，
  不翻译也不改写；Tool Dock 迁移只走 ADR-0034/0035 的纯布局接口；Workspace/Tab/Run 的身份与生命周期不变。
- 不扩大采集上限、不放宽 ADR-0164 的公开诊断白名单、不新增 Tauri 权限、不伪造证据。
- 视觉改动要检查 System/Light/Dark 三种外观，以及 1440×920 和最小窗口 1080×700 两种尺寸。
  跨 Host/Worker 的改动要做原生冒烟；Browser Mock 不能代替原生验收。
  原生 GUI 无法验收时（例如桌面被锁），在 PR 中写明待验收，不能写成已验收。
- 各阶段的浏览器与原生证据统一留在主仓库的忽略目录 `target/ui-audit-evidence/<阶段>/`，
  不随阶段 worktree 清理；阶段 2 使用 `target/ui-audit-evidence/phase-2/`。

## 阶段

| 阶段 | 范围 | 完成条件 | 状态 |
| --- | --- | --- | --- |
| 0 | 巡检报告与本台账 | 两份文档进入 `docs/research/` | 已合入 [#609](https://github.com/prisena/prisena/pull/609)，`7bb9fe31` |
| 1 | 三个状态缺陷：F01、F09、F10 | **F01**：新批次草稿的自动目录名跟随 Scale Factor 变化；手改过的名称保留；已完成批次的冻结信息不变。**F09**：保存/复制/取消/失败提示绑定到产生它的 `captureToken`，token 变化时清除旧提示，旧 token 晚到的异步结果不写入当前提示。**F10**：页面通过 `view.reveal` 请求 Properties 等主侧栏 Tool 时，若主侧栏正显示 Generator 或 Connections，就切回工具视图，使被请求的 Tool 可见；Dock 接口与布局投影不变，也不经 Workspace reducer 移动 Tool。三项各有回归测试 | 已合入 [#610](https://github.com/prisena/prisena/pull/610)，`e54392c6` |
| 2 | 查询失败与 Run 命名：F02、F03 | **F02**：`queryPlanningFailed` 等失败码在 Query 区显示类型化的可操作提示，例如检查表名/列名，并列出当前 Session 实际注册的表；原始码、subject 和已有的有界诊断作为详情原样保留；同一失败不再在 Toast、编辑器下方和 Properties 重复出现三遍；成功执行后错误清除，旧 Run 保留。**F03**：Run 有稳定的展示名（Workspace 内单调递增的序号加 SQL 摘录），用于 Tab、面包屑/页头、Quick Access 和结果标题；精确的 job handle 在详情和提示中仍可查看；Run 身份、生命周期和 SQL 证据不变 | 已合入 [#611](https://github.com/prisena/prisena/pull/611)，`ad66f197`；阶段 2 原生交互已复核，见[验收记录](ui-audit-native-acceptance-20261007.md) |
| 3 | 诊断：回调 warning 与故障后录制缺口 | **回调**：原生复现 `[TAURI] Couldn't find callback id`，确定是哪一类回调（事件监听、Job Channel 还是 invoke）在什么生命周期点失效；若是真实的泄漏或时序问题，在所属接缝修复并补测试。**缺口**：查清 Worker 故障后，同一 Host 后续每份录制为什么都带着 `closedRealms=1 / missingFinal=2`，直到 Host 重启；新的录制代际只应期待本代仍存活的来源，真实丢失只计入发生丢失的那份录制。若找不到根因，提交诊断记录，不做猜测性修复 | 已合入 [#612](https://github.com/prisena/prisena/pull/612)，`c7186c72`；原生 capture 代际通过，warning 事件归属已定位、注销根因仍 pending，见[验收记录](ui-audit-native-acceptance-20261007.md) |
| 4 | 布局与信息密度：F04、F05、F07、F08 | **F04**：Generator 的步骤区独立滚动，操作区占用真实高度，聚焦的输入滚动到操作区上方。**F05**：录制预览显示友好的阶段名，原始码作为次要信息；预览区独立滚动，导出操作始终可见；按时限、Job 结束或延长上限到时自动结束时只给出状态提示，不弹模态框；显式 Stop（含原生菜单）和 Save last 30 s 的 Watching 快照才自动打开预览。需要的结束原因由 Host 状态提供。**F07**：结果区的最大化入口更明显，上下文说明可收起；依 ADR-0035 保留显式可见 Panel 的尺寸，不自动隐藏或缩小；已分配 Tool 仅因当前 Tab 不适用时，显示诚实的紧凑说明和 Hide Panel（现有 `region.toggle`）；真正未分配的区域及 Tool 拖动期间保留投放提示。用户的布局选择保留，全部经 Dock 意图与投影实现。**F08**：Opening & Resources 先给出容量、当前使用和状态的摘要，cohort/revision/ACK 等精确身份放进可展开的详情，值保持完整 | 已合入 [#613](https://github.com/prisena/prisena/pull/613)，`b87ed363`；指定原生交互已复核；N03 后续布局修复原生通过，见[验收记录](ui-audit-native-acceptance-20261007.md) |
| 5 | Plan Profile 的截断告警：F06 | 截断短缺关联到真实算子，同类短缺合并为带数量和位置的摘要（跨作用域的重复只显示一次并注明来源）；Profile 默认突出关键指标；每节点预算与全部短缺证据保留，不补齐比例，不扩大采集上限 | 已合入 [#614](https://github.com/prisena/prisena/pull/614)，`10b9c876`；原生证据呈现通过；N03 后续修复在保留 Panel 和展开 warning 时原生通过，见[验收记录](ui-audit-native-acceptance-20261007.md) |

## 阶段 1 验证（2026-10-07）

- 自动化：`bun run typecheck`、`bun test tests`（1,626 pass，0 fail；148 个文件，30,536 个断言）、
  `bun run build`、`bun run frontend-selection:check`（6 组选择）和 `git diff --check` 通过。
  回归测试覆盖自动名与手改名、新批次与活动/完成快照、旧 token 晚到的导出/复制/预览/控制失败，
  以及文件页和 Page Detail 从各 Activity 请求 Properties；其他 Tool 区域和 Editor Window 保持原有 Activity 行为。
- 浏览器：Browser Mock 在 Light / Dark / System、1440×920 / 1080×700 的 6 组外观与尺寸中，
  自动名与手改名检查和 18 次主侧栏 Properties 请求通过。这仅是呈现证据。
- 原生：在 `ebdd36eb` 的隔离 `tauri build --debug` bundle（独立 productName / identifier、ad hoc 签名）中，
  匹配 Worker admission 后以 AX 动作和键盘输入复核真实文件。F01 自动名保留时间戳跟随 Scale，手改名在后续
  Scale 变化时保留；F09 保存 A 后经原生菜单开始并冻结 B，B 未导出时无已保存提示，B 保存/取消保存显示对应提示；
  F10 文件页与 Page Detail 从 Generator / Connections / Explorer 请求 Properties 的 6 组检查通过，
  Properties 的 subject 和主侧栏位置保留。阶段 1 原始证据目录 `target/ui-audit-1/` 随 Lead 在合入后删除该 worktree 而被删除；
  原始附件现已不可恢复，验证结论记录在本节及 [PR #610](https://github.com/prisena/prisena/pull/610)，
  `/tmp/ui-audit-1-*.log` 的自动化日志仍保留。
- 小窗口 Generator 的步骤遮挡仍按 F04 留到阶段 4，本阶段没有改动它。此处仅记录三个状态缺陷的原生复核，
  不扩大为远程或发行验收。

## 阶段 2 验证（2026-10-07）

- 实现源：`1dca1178`。API 的 `FormatJobFailure` 保留为前端结构化状态，不解析引擎文本。
  Query 编辑器是唯一的主要失败提示；提示放在 SQL 上方，最小窗口也能直接看到指导。
  Properties 展示已交付文件的证据与 Open caveats，Query 执行失败不再混进这些证据。
  `queryPlanningFailed` 使用类型化文案，并按 `data`、当前 overview 的实际 Query tables 顺序列出表；
  原始 code / subject、已有诊断和截断/省略标记留在可展开详情中，ADR-0164 白名单不变。
- Run 序号在 Workspace 成功接纳 Run 时分配，跨 Session 与 Editor Window 单调递增；关闭后不复用，
  不持久化，也不参与身份。SQL 摘录折叠空白、最多 64 个 Unicode 码点（含省略号），原始 SQL 不变。
  Tab、导航历史、面包屑、Quick Access、Summary / Results / Arrow / Plans 及 Phase Pair 页头、
  Run Result 与 Query 的 run-summary 共用名称；精确 handle 保留在详情和 hover / title 中。
- 自动化：`bun run typecheck`、`bun test tests`（1,644 pass，0 fail；151 个文件，30,605 个断言）、
  `bun run build`、`bun run frontend-selection:check`（6 组，含 `parquet-preview-no-query`）和
  `git diff --check` 通过。18 项新增回归测试覆盖序号分配/不复用、Editor Window 投影、名称与源上下文、
  诊断有无/截断/省略/未知码、唯一主要 alert，以及成功清除失败并保留旧 Run。
  Standards 与 Spec 分别复核；数字格式化及 Plans 页头的两处遗漏已修正，复核后均无遗留问题。
- 浏览器：Browser Mock 在 Light / Dark / System、1440×920 / 1080×700 的 6 组组合中检查失败指导、
  Run 名称与 Quick Access；另外在 Light / Dark 和两种尺寸中检查 Plans，并检查 Phase Pair 页头。
  脚本显式注入类型化的失败以检查呈现，随后产生 3 个不同 SQL 的 Mock Run；成功后的 alert 清除，
  已有 Run 保留，名称及 handle 可查看，页面没有水平溢出。这仅是呈现证据，不证明 DataFusion 执行。
- 原生：实施时因 `locked=1 onConsole=1` 为 native GUI pending。后续在 `5b76c9ab` 隔离 debug bundle
  中完成无效表的单一失败指导、真实表与原始详情 → 修正 COUNT 成功/清除，以及三个不同 SQL 的 Run
  名称、Quick Access、handle 与 Editor 投影；[原生验收记录](ui-audit-native-acceptance-20261007.md)。
- 证据：主仓库忽略目录 `target/ui-audit-evidence/phase-2/` 中的 `binding.json`、`browser-smoke.mjs`、
  `browser-smoke.log`、截图与对应 DOM / AX JSON、自动化日志、`native-status.json` 和 `review.md`。
  `CONTRIBUTING.md` 已补充 test-only happy-dom fixture、SSR 与真实浏览器测试的区别。

## 阶段 3 验证（2026-10-07）

- [诊断记录](ui-audit-phase3-diagnosis-20261007.md) 分别记录两个异常，未将它们推断为同一原因。
  回调警告的审计 id 缺少注册归属和逐条时间；锁定版本的 Tauri 脚本与 API 在受控 IPC 中复现
  排队事件及 unlisten 失败的重复 warning，Channel 顺序/end 实验正常。本阶段不改回调代码，
  记录了用 Web Inspector 断点定位第一个原生 warning 的实验。
- 捕获缺口由三个已复现的生命周期问题组成：丢失连接仍持有 open 诊断端点；新 Begin 仅看引用计数，
  重复纳入已关闭端点；已退出 receiver 等待一秒 Off 确认，耗尽 WebView final 窗口。
  修复以原子 unavailable 标记业务退出，诊断 consumer 完成 socket/线程退出并排除关闭端点，
  保留旧代 Off 的未报告 closure 与尾部。差分实验恢复旧 registry/receiver 后复现 **1/2/invalid=0**。
- 自动化：`cargo fmt --all -- --check`、`cargo test --workspace --locked`（772 pass，0 fail，20 ignored）、
  `cargo clippy --workspace --all-targets --locked -- -D warnings`、`bun run worker:build`、
  `bun run typecheck`、`bun test tests`（1,644 pass，0 fail；151 个文件，30,605 个断言）、
  `bun run build`、`bun run frontend-selection:check`（6 组）与 `git diff --check` 通过。
  六项新增普通 Rust 回归检查关闭端点的代际排除、Off 尾部、已退出确认、休眠 receiver 清理与缺失 final 的真实性。
- 真实 Worker：下列 ignored suite **7 pass，0 fail**，覆盖 supervisor/posix_spawn/Seatbelt、
  独立 FD202、Open/Query/Generate、资源与真实 spill、诊断 retirement 后同一进程继续 Query、Worker 丢失与 Retry。
  新增捕获回归保留 Lost Session/旧连接，故障代为 **1/0**，后两代为 **0/0 → 0/0**，第三代包含新 Worker 的
  Open/COUNT；final 是通过正式 recorder ingress 提交的模拟 WebView 输入。另一个单测故意不交付两个 final，
  故障捕获仍为 **1/2**，没有清洗冻结计数。同步 spawned fixtures 共用测试用的进程级 revision 序列，
  避免原有资源 probe 的固定 Off revision 与下一 fixture 的序列冲突；生产 revision 接口不变。

```bash
# 在阶段 worktree；target 使用主仓库的共享编译目录。
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target bun run worker:build
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target \
PRISENA_SMOKE_WORKER=/Users/xunixhuang/Source/mine_project/prisena/target/debug/prisena-default-worker \
PRISENA_RESOURCE_PRESSURE_FIXTURE=/tmp/prisena-p4-reservation-pressure.parquet \
cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --lib spawned_worker_ \
  -- --ignored --nocapture --test-threads=1
```

- Standards 复核发现 Off 休眠 receiver 未被唤醒的问题，已补充诊断侧 retirement 与确定性回归；
  修复后 Standards / Spec 两条复核均清零。
- 原生：实施时因桌面锁定 pending；后续 `5b76c9ab` 的真实 Owner/Editor final 复核通过：同一 Host 的
  正常 / loss / 无新 Worker / Retry 后两次 capture 为 **0/0 → 1/0 → 0/0 → 0/0 → 0/0**，全部 invalid=0。
  首个 warning 属于 `format-capability-directory-changed`，在 Open 阶段出现；另有 Settings 事件 warning。
  首个 id 的早期 register/unregister 与 native unlisten 结果未捕获，清理根因仍 pending，未猜测性修复。
  Recording 的 workerTailUnavailable=1 是预期 Host Stop/deadline 保守策略，包括没有 Worker 参与时；
  原验收预期的 0 不正确，产品不改。Watching 内真实 Query 的 Worker clock aligned 且该计数为 0。
  详见[原生记录与 N01/N02](ui-audit-native-acceptance-20261007.md)。
- 证据：主仓库 `target/ui-audit-evidence/phase-3/` 中的 manifest 摘录、五个 red 日志、green/gate 日志、
  `tauri-event-lifecycle.mjs` 及两次实验日志、`headless-capture-coverage.json`、`binding.json`、
  `native-status.json` 和 `review.md`。普通 debug 链接仍输出既有的 macOS `__eh_frame` compact-unwind size warning；
  Clippy `-D warnings` 通过，本阶段没有修改链接配置。

## 阶段 4 验证（2026-10-07）

- **F04**：Generator 表单分为独立滚动的步骤区和占用真实布局高度的 launch 区，替代 sticky 操作区。
  展开步骤和 Continue 导航滚动到最近可见位置并保留焦点；输入聚焦时滚动到操作区上方。
  Browser Mock 在 3 种外观 × 2 种尺寸 × Panel 显示/隐藏中，48 次步骤鼠标/Tab 导航与
  4 次最小窗口末尾 Format 输入聚焦检查通过；四个步骤的标题始终可到达。
- **F05**：Realm/Operation/Stage/Code 四份 `Record<生成枚举, MessageKey>` 共覆盖 3/6/104/203 个值，
  阅读标签与完整 wire 名并列；Copy summary 的 wire 文本不变。预览表格在自己的区域滚动，
  header 和 Export/Copy/Discard 在最小窗口保持可见。Host 状态的 `endReason` 与 owner 的
  `captureToken` 同时存在/消失，来自同一份冻结事实；`manual`（含原生菜单 Stop）与
  `watchingSnapshot` 自动打开，`deadline`/`jobsSettled`/`extensionLimit` 仅礼貌宣布 Ready。
  五种结束原因的 DOM 回归和浏览器 fixture 通过，阶段 1 的 token 消息回归仍通过。
- **F07 / ADR-0035 决定**：不自动隐藏或缩小 Panel。纯布局投影区分未分配、不适用与已收起，
  React 只呈现该状态和发送现有可见/最大化意图。Generation Tab 的不适用 Panel 保留 requested size，
  Hide Panel 可一次关闭；实际 Tool pointer drag 恢复投放邀请。Run Result 标题条显示文字最大化操作，
  context 可收起，窗口内切换 Tab 后仍保留选择；焦点返回同一语义的恢复控件。
  1440×920 的同一个录制 Mock Run，变更前与变更后普通 Panel 的结果 viewport bounding height
  均为 **176 px**（原巡检约 186 px；没有擅改 requested 220 px）；收起 context 后宽度从
  **1067 → 1314 px**，高度仍为 176 px；显式最大化后为 **1362×817 px**。
  scrollbar 内侧 clientHeight 对应 **168 / 176 / 817 px**，与 bounding height 分开记录。
  1080×700 显式最大化后 bounding height 为 **597 px**。Arrow 分页/虚拟化与 Run 身份不变。
- **F08**：Opening & Resources 先列配置/有效容量、上次 ACK 的使用和状态；没有 Worker、未知读数和
  Refresh 失败都不推断零。精确 producer/entry/epoch/cohort/revision/ACK 和原始 byte count 在原生
  `details` 中完整保留，pending policy 仍在折叠详情外可见。Full SettingsWindow 的浏览器 fixture 在
  Ready / no Worker × 六组外观与尺寸中检查摘要、键盘展开、完整身份、Refresh 返回 ACK 42 与无水平溢出。
- 自动化：`bun run typecheck`、`bun test tests`（1,669 pass，0 fail；154 个文件，31,021 个断言）、
  `bun run build`、`bun run frontend-selection:check`（6 组，含 `parquet-preview-no-query`）、
  `cargo fmt --all -- --check`、`cargo test --workspace --locked`（773 pass，0 fail，20 ignored）、
  `cargo clippy --workspace --all-targets --locked -- -D warnings`、`bun run wire:check` 与 `git diff --check` 通过。
  Rust 仅新增 owner 状态字段、从冻结事实的投影和对应回归；不改变录制、Job、权限或采集上限。
- 原生：实施时桌面锁定；后续 `5b76c9ab` 隔离 bundle 的 60 s deadline 不弹窗、WebView/Help Stop 与
  Watching snapshot 弹窗、最小窗口预览内滚动、Generator、结果最大化/context、不适用 Panel Hide、Settings
  摘要/详情与真实 ACK 11→12 均通过。Worker 丢失时资源 use/status 为 unavailable、不假定零。
  1440×920 的结果 AXTable frame 为普通 **1067×176**、收起 context **1314×176**、最大化 **1362×817**；
  1080×700 最大化 **1002×597**，同一构建的布局操作未自动改 requested size。Light/Dark/System 有原生截图，
  未重复完整浏览器矩阵；详见[阶段 4 原生验收](ui-audit-native-acceptance-20261007.md)。
- 证据：主仓库忽略目录 `target/ui-audit-evidence/phase-4/`；包含 baseline/result geometry、Generator
  交互记录、performance/settings fixture 检查、Light/Dark/System 的截图与对应 DOM/AX、自动化日志、
  原生锁定状态与 review 记录。阶段 worktree 移除不会删除该目录。

## 阶段 5 验证（2026-10-07）

- **F06 根因**：`finish_artifact` 将 projection 的原 warning 复制进 artifact；`PlanPane`
  又串联 Run / Artifact / Projection 三个作用域。COUNT 的三条保留 warning 中，指标截断句
  来自 Artifact 和 Projection 各一次，Run 的概括句是另一条，不是第三次同句。
- 节点可选的 `shortfalls` 按 14 个闭合 kind 各占一个槽，每节点最多 14 条、每投影最多
  28,672 条；每条引用自身 projection 最多 16 个原 warning 索引。指标/属性/标签/UTF-8
  字节遗漏只报实测值；未遍历子树只报已见入口的至少数量，标签数量只计保留指标。warning
  达到作用域上限仍保留节点事实，无猜测、跨 phase 匹配或原文本改写。全部既有
  `PlanEvidenceLimits` 不变；这是 v1 派生投影的可选有界字段，不改变 ADR-0007/0008 的权威或身份契约。
- 摘要按原字符串精确分组，显示保留出现次数、来源作用域和真实算子入口（每页 8 个），原文可键盘展开；
  总数仍是保留的 warning 条目数。Map / Inspector / Profile 显示具体遗漏与限额。紧凑 Map
  与 sequence 行沿用既有几何，把短缺放入副行；完整 native label 保留在 hover / ARIA / Inspector。
- Profile 按固定顺序展示实有的 `output_rows`、`elapsed_compute`、`bytes_scanned`、
  `output_bytes`、`peak_mem_used`、`spill_count`、`spilled_bytes`；值、单位、scope、partition
  和 labels 保持原义，不合并观测。其余指标由原生 disclosure 展开，8 算子 / 每关键名 4
  观测 / 其他指标 8 观测的呈现分页不改变采集，算子翻页回到窗口顶部；原序列虚拟列表、键盘导航与不完整时禁用相对条继续保留。
- 真实 spawned Worker：COUNT 返回 6,000 行总数，保留 **6 算子 / 189 指标 / 127 序列**，
  AggregateExec 节点 3 精确遗漏 **8** 个指标，RepartitionExec 节点 4 精确遗漏 **58** 个，限额均为 64。
  多算子聚合查询保留 **8 算子 / 432 指标 / 232 序列**，六个算子有实测短缺。
  两者通过真实 supervisor / posix_spawn / Seatbelt / Host Query frame，断言原执行绑定、
  真实节点 ID、索引和上限；headless 冒烟不能替代 WKWebView。
- Browser Mock：按正式 ignored `record_browser_mock_payloads` 重录 Parquet 和开发 CSV；只有
  两个 `query-run.bin` 改变，未手改任何录制，其他录制文件不变。结果的 SQL、tables、columns
  和保留数据另做前后比较；timings/metrics 允许随真实执行变化。
- 浏览器：Light / Dark / System × 1440×920 / 1080×700 × COUNT / 多算子，检查
  Map / Raw / Profile 和序列，共 48 张截图；disclosure Enter、算子定位、Inspector 短缺、
  分页与不完整相对条检查结果记录在主仓库证据目录。
- 自动化：`bun run typecheck`、`bun test tests`（1,684 pass，0 fail；156 个文件，31,100 个断言）、
  `bun run build`（产物不含录制）、`bun run frontend-selection:check`（6 组，含 no-Query 选择）、
  `cargo fmt --all -- --check`、`cargo test --workspace --locked`（最终整轮 778 pass，0 fail，20 ignored）、
  `cargo clippy --workspace --all-targets --locked -- -D warnings`、`bun run wire:check` 与 `git diff --check` 通过。
  `RUST_TEST_THREADS=1 cargo test --workspace --locked` 也为 778 pass / 20 ignored；Query 单测 26 pass，
  真实 spawned-Worker Query 与正式 Mock 重录各 1 pass。新的短缺事实回归覆盖 105→64 指标、属性、
  标签、UTF-8、warning 上限、图入口下界和确定性；前端覆盖跨作用域计数、下界契约、2,048 算子
  的有界入口和 17 算子的翻页回顶。浏览器共 193 项检查通过，包含生产图标字体。
- Rust 默认并发运行曾在未修改的 `prisena-worker-diagnostics` 测试
  `all_received_rights_are_closed_even_when_packet_is_malformed` 遇到 FD 总数断言失败，
  继而 poison 同组锁；单独复跑该 crate 也曾失败，另有全量并发和串行复跑通过。
  保留全部失败日志，不改动诊断测试，也不处理 Lead 指出的凭据请求测试 flake。
- 原生：实施时桌面锁定；后续 `5b76c9ab` 的真实 COUNT 为 **6/189/127**，多算子 Query 为
  **8/432/219**（算子/指标/序列），两者的 Map/Raw/Profile、作用域合并、原文展开、节点短缺、key metrics
  与不完整时抑制相对条通过。Light 大窗口和 Dark 最小窗口均检查；最小窗口的可阅读检查隐藏 Panel。
  另有 **N03 未通过**：1080×700 同时保留 Panel 并展开指标 warning，Map 全区仅 74 points、图面不可见；
  显式隐藏 Panel 后为 298 points。未自动缩小 Panel，初次验收 PR 未修复；[阶段 5 原生记录](ui-audit-native-acceptance-20261007.md)。
- 证据：主仓库 `target/ui-audit-evidence/phase-5/`，含真实 frame/header、Mock 比较、
  浏览器截图及 DOM/AX、交互检查、自动化日志、绑定、原生状态与复核记录。worktree 清理不会移除它。

```bash
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target bun run worker:build
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target \
PRISENA_SMOKE_WORKER=/Users/xunixhuang/Source/mine_project/prisena/target/debug/prisena-default-worker \
PRISENA_PLAN_EVIDENCE_OUTPUT=/Users/xunixhuang/Source/mine_project/prisena/target/ui-audit-evidence/phase-5 \
cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,query,generate --lib \
  spawned_worker_query_locates_bounded_plan_shortfalls_on_real_operators \
  -- --ignored --nocapture --test-threads=1
CARGO_TARGET_DIR=/Users/xunixhuang/Source/mine_project/prisena/target \
cargo test -p prisena-default-worker --locked --no-default-features \
  --features plugin-parquet,plugin-csv,query --lib record_browser_mock_payloads \
  -- --ignored --nocapture --test-threads=1
```

## N01 后续验证（2026-10-07）

阶段 3 表格与初次原生收尾段落保留各自构建时的状态；此后 callback 根因已经确认并修复，
不再 pending。不是订阅 churn：真实 realm consumers 在模拟 Open/revision/settings/refresh/React
更新前后保留目录 listen/unlisten 1/0、Settings 3/0；SettingsWindow 才增加至 4/0，关闭回到 4/1。
根因是 warm Editor 在 child 注册 callback，继承的 IPC 却由 Host 当作 Owner，事件交付到错误 callback Map。

- 两个 native application-event adapter 经 Owner 的 exact-child bridge 注册。Closed names 仅目录与 Settings，
  每 Editor 最多五个，window lifetime 与 projection reconnect 分开；关闭、dispose 和 late install 恰好一次 cleanup，
  清理失败走现有错误面。Child generated 解码、store/设置语义不变；无 Rust、wire、权限或 ADR 变更。
- 三个新测试覆盖真实 consumers 的订阅计数、production adapters 的 child-realm red/Owner green，
  以及真实 Tauri API/host 接缝的 child 授权、界限与 late cleanup。
  `bun run typecheck`、`bun test tests`（**1,687 pass / 0 fail，159 files**）、`bun run build`
  （7 assets，无 mock recordings）、`bun run frontend-selection:check`（六个 selection）通过。
  Code Standards / Spec 复核清零；文档事实/链接与 `git diff --check` 通过。
- 原生 cold baseline `ae74b4a6` Open/settings counter **0 → 2 → 5**；隔离 fix bundle `ed0ab174`
  相同 flow **0 → 0 → 0**，Owner Map 持有全部两个目录/六个 Settings 回调。
  COUNT 6,000、Editor 打开、Owner Light 同步到 child、Run 返回并关闭 Editor 后仍无 warning。
  另启全新 Host 32184、不清 Console/不暂停，重复冷启动相同流程仍是 0 → 0 → 0。
  [native follow-up](ui-audit-native-acceptance-20261007.md#n01-后续根因与原生复核2026-10-07)
  绑定两份构建、签名后 hash、counter AX/截图、callback 元数据与第一轮 debugger 限制。
- Browser Mock 的已加载 recorded document/Run 启动呈现，Light/Dark × 1440×920/1080×700 和最小 Dark
  Settings 通过，无横向溢出；它不证明 native listener transport，后者由上述真实 bundle 流程证明。
- 主仓库证据 `target/ui-audit-evidence/native-followup-20261007/{n01-main,n01-fix}/`，不随 worktree 删除。
  测试 App/Worker/helper 清理，Lead caffeinate PID 75257 保留，不触碰所有者 config、vault、Keychain、AWS。

## 收尾（2026-10-07）

阶段 0–5 已全部合入 `main`（#609–#614）。巡检的 10 项发现均已处理：F01–F10 已修复或改进；
两项异常中，Worker 丢失后的录制缺口已修复并经原生同一 Host capture 复核；Tauri 回调 warning 仍存在，
本次原生首个 warning 已定位为目录事件，原始注销根因仍未确定，不回推原审计的随机 id。

- **阶段 3 测试隔离回归，已修复**：#612 新增的两个 receiver 生命周期测试没有持有
  `prisena-worker-diagnostics` 的 `SERIAL` 锁。它们与比较进程级 FD 数量的
  `all_received_rights_are_closed_even_when_packet_is_malformed` 并发时，后者失败并 poison 该锁，
  连带其余端点测试失败。阶段 5 记录的 FD 断言失败即来源于此，而不是该测试本身不稳定。
  [#615](https://github.com/prisena/prisena/pull/615)（`128d7067`）让两个测试持有同一把锁。
  重复运行 `cargo test --locked -p prisena-worker-diagnostics --lib`：#612 之前（`ad66f197`）80 次中 1 次失败；
  #612 之后（`b87ed363`）80 次中 18 次失败，以 FD 断言为主；修复后 192 次没有 FD 断言失败。
- **两个既有不稳定测试，所有者批准后已修复**（均为产品竞态，不只是测试问题）：
  - `prisena-worker-diagnostics` 的 `host.probe()` 断言（例如
    `stop_during_spawn_sends_bootstrap_stop_and_proofs_require_sent_ticket`、
    `off_parks_immediately_without_reads_clocks_or_next_business_action`）：#612 之前已出现；
    #615 后 192 次中 7 次失败均从这里开始，并因锁 poison 连带其他测试。根因是调用方直接 try-send
    探针，会与 receiver 的读包和 Begin 后立即多发的续期 Begin 争锁而放弃，且失败的探针也登记了 ticket。
    [#618](https://github.com/prisena/prisena/pull/618)（`8a7452c3`）改由 receiver 发送合并后的探针，
    未发出时在 1 秒内每 10 ms 有界重试，只有真正发出的探针登记 ticket；Begin 时重置续期起点；
    测试锁容忍 poison。该 crate 的 lib 测试由修复前 200 次中 12 次失败降为 0 次（Lead 复跑 200 次为 0）。
  - `prisena-core` 的 `host::tests::a_remote_opens_credential_request_and_answer_travel_on_its_channel`：
    修复前 200 次中 5 次失败（`AwaitingCredentials` 与 `Failed`）。除测试第二次读取过早接受旧快照外，
    Host 在答复后清除认领标记，保留的旧快照可以再次领取同一凭据请求。
    [#617](https://github.com/prisena/prisena/pull/617)（`ea2601dc`）保留已答复的 nonce、只接受当前快照的请求，
    测试改为等待真实终态。修复后 200 次 0 失败（Lead 复跑 120 次为 0）。不涉及密钥处理、vault 或权限。
- **原生 GUI 收尾已执行，保留未通过项**：所有者批准后，在 `5b76c9ab` 的单一隔离 debug bundle 中
  完成阶段 2–5 的实际 WKWebView、原生菜单与 NSSavePanel 流程；
  [完整验收记录](ui-audit-native-acceptance-20261007.md)绑定 Host/Worker hash、各 flow、截图/AX/导出。
  1. 阶段 2 的失败指导/成功清除与 Run 名称通过；阶段 4 的指定交互通过。
  2. 阶段 3 的 loss 仅计入发生代，后续三份 capture 不继承闭合/缺 final；首个 callback warning 的目录
     事件归属已确认，但早期注销与 native unlisten 结果缺失，**N01 根因仍 pending**。
  3. **N02 是预期 Host 策略，非缺陷**：Stop/deadline 不等 Worker final flush，保守标记
     `workerTailUnavailable=1`，即使没有 Worker 参与；原验收预期有误，真实计数和产品不改。
  4. 阶段 5 的真实短缺/作用域/关键指标与绝对证据通过；**N03 最小窗口组合布局失败**：同时保留 Panel
     并展开 warning 后图面不可见，用户显式隐藏 Panel 可恢复。初次验收只记录；后续修复与复核见下文。
  证据在主仓库 `target/ui-audit-evidence/native-20261007/`，不会随 worktree 清理删除。17:54:19 +0800
  已退出测试 App/Worker/helper，没有 worker-owned caffeinate；Lead 的 caffeinate PID 75257 保留，由 Lead 停止。

## N03/N02 后续验证（2026-10-07）

- N03 根因：warning 原文展开占用 artifact 的真实高度，fill surface 的可收缩 flex 没有高度下限，
  最小窗口的 Map 图面被压到 0。修复让 focusable artifact 滚动，并给 Map/Raw/Profile 240 CSS px
  surface 下限；警告自身仍以 128 px 为上限、可聚焦、具名。原文、分页与虚拟化不变；Panel 仍为请求的 220。
- `bun run typecheck`、`bun test tests`（**1,686 pass / 0 fail，157 files**）、`bun run build`
  （7 assets，无 mock recordings）与 `bun run frontend-selection:check`（六个 selection）通过。
  新增两个结构回归验证可聚焦滚动与高度下限。只改 frontend/docs，无 Rust、wire、能力或 ADR 变更。
  Standards / Spec 并行复核无代码问题；文档事实、相对链接和 `git diff --check` 通过。
- Browser Mock：Light/Dark × 1440×920/1080×700 × Map/Raw/Profile 的 12 个展开警告视图通过，
  两个 warning 组均展开、Panel 220、没有横向溢出。最小 surface 为 240 / 图面 142；大窗口相同状态
  临时使用旧 flex 规则的 surface 修复前后均为 305。只作为呈现证据。
- 原生：`ae74b4a6` 再次复现 exact N03（全 Map 73.65625 / 图面 0）。隔离 debug bundle `e0f3c1ed`
  保留 Panel 220，Map 全区 240 / 图面 142，artifact 聚焦后 PageDown 到达实际算子；Light/Dark 最小窗口
  Map/Raw/Profile 和 1440×920 复核通过。原文展开后可以需要滚动，未声称所有区域同时可见。
  [完整 follow-up](ui-audit-native-acceptance-20261007.md#n03-后续修复与原生复核2026-10-07)
  保留源、签名后 Host/Worker hashes、测量与截图文件名。
- N02 仅修正文档：Host Stop/deadline 不等 Worker final flush、即使没有 Worker 也保守标记尾部不可用；
  Watching 不使用该标记。`docs/PLUGINS.md` 和 `docs/ARCHITECTURE.md` 明示此策略，原始 manifest 不改。
- 主仓库证据：`target/ui-audit-evidence/native-followup-20261007/n03/` 及 `n01-main/` 的基线，
  不随 worktree 删除。N03 App/Worker 已正常退出，Lead caffeinate PID 75257 保留。

## 不在本计划内

- 性能优化本身：巡检的录制没有 `comparisonContext`，不能作为优化前后的对照。若要优化，另行固定 fixture、构建、
  设置与操作序列，分别重复测量冷路径和热路径。
- SF 1 压力样本、真实 S3 网络鉴权、release 安全门禁、开发 `csv` 插件：沿用巡检报告的限制，不在这里补测。
