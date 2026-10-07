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
| 2 | 查询失败与 Run 命名：F02、F03 | **F02**：`queryPlanningFailed` 等失败码在 Query 区显示类型化的可操作提示，例如检查表名/列名，并列出当前 Session 实际注册的表；原始码、subject 和已有的有界诊断作为详情原样保留；同一失败不再在 Toast、编辑器下方和 Properties 重复出现三遍；成功执行后错误清除，旧 Run 保留。**F03**：Run 有稳定的展示名（Workspace 内单调递增的序号加 SQL 摘录），用于 Tab、面包屑/页头、Quick Access 和结果标题；精确的 job handle 在详情和提示中仍可查看；Run 身份、生命周期和 SQL 证据不变 | 已实现：结构化失败由 Query 编辑器单处提示；Run 使用 Workspace 序号与 64 个 Unicode 码点的 SQL 摘录。1,644 项 Bun 测试、typecheck、build 与 6 组前端选择检查通过；浏览器复核通过；native GUI pending（桌面锁定）。待 Lead 复核合入 |
| 3 | 诊断：回调 warning 与故障后录制缺口 | **回调**：原生复现 `[TAURI] Couldn't find callback id`，确定是哪一类回调（事件监听、Job Channel 还是 invoke）在什么生命周期点失效；若是真实的泄漏或时序问题，在所属接缝修复并补测试。**缺口**：查清 Worker 故障后，同一 Host 后续每份录制为什么都带着 `closedRealms=1 / missingFinal=2`，直到 Host 重启；新的录制代际只应期待本代仍存活的来源，真实丢失只计入发生丢失的那份录制。若找不到根因，提交诊断记录，不做猜测性修复 | 未开始 |
| 4 | 布局与信息密度：F04、F05、F07、F08 | **F04**：Generator 的步骤区独立滚动，操作区占用真实高度，聚焦的输入滚动到操作区上方。**F05**：录制预览显示友好的阶段名，原始码作为次要信息；预览区独立滚动，导出操作始终可见；按时限、Job 结束或延长上限到时自动结束时只给出状态提示，不弹模态框；显式 Stop（含原生菜单）后才打开预览。需要的结束原因由 Host 状态提供。**F07**：结果区的最大化入口更明显，上下文说明可收起；当前 Tab 没有可显示的 Tool 时，不留下大块空 Panel；用户的布局选择保留，全部经 Dock 意图与投影实现。**F08**：Opening & Resources 先给出容量、当前使用和状态的摘要，cohort/revision/ACK 等精确身份放进可展开的详情，值保持完整 | 未开始 |
| 5 | Plan Profile 的截断告警：F06 | 截断短缺关联到真实算子，同类短缺合并为带数量和位置的摘要（跨作用域的重复只显示一次并注明来源）；Profile 默认突出关键指标；每节点预算与全部短缺证据保留，不补齐比例，不扩大采集上限 | 未开始 |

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
- 原生：**native GUI pending**。检查桌面得到 `locked=1 onConsole=1`，本阶段原生 GUI 流程待解锁后
  在隔离 debug bundle 中执行：无效表 → 修正 SQL → `COUNT(*)` 成功，以及 3 个 Run 的名称与 handle。
- 证据：主仓库忽略目录 `target/ui-audit-evidence/phase-2/` 中的 `binding.json`、`browser-smoke.mjs`、
  `browser-smoke.log`、截图与对应 DOM / AX JSON、自动化日志、`native-status.json` 和 `review.md`。
  `CONTRIBUTING.md` 已补充 test-only happy-dom fixture、SSR 与真实浏览器测试的区别。

## 不在本计划内

- 性能优化本身：巡检的录制没有 `comparisonContext`，不能作为优化前后的对照。若要优化，另行固定 fixture、构建、
  设置与操作序列，分别重复测量冷路径和热路径。
- SF 1 压力样本、真实 S3 网络鉴权、release 安全门禁、开发 `csv` 插件：沿用巡检报告的限制，不在这里补测。
