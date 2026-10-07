# 原生页面与可观测性巡检 · 2026-10-07

本轮 macOS 原生本地页面与代表状态巡检已完成，包括连接、vault、取消、窗口关闭和 Worker 恢复补测。发现 3 个可重复的状态缺陷，以及 7 项体验改进。profiling 样本中最大 React 渲染耗时 14 ms，主线程延迟下界最大 50 ms；没有据此发现持续渲染瓶颈。

本机留存 **39 段录制 / 17,717 条 canonical records**。单文件 HTML 报告、原生导出、截图、AX 快照、绑定信息、独立回读和哈希索引位于 `target/ui-audit-20261007/`（忽略目录，不作为源码提交附件）。HTML 内嵌截图，可独立打开。

## 版本与样本

- 本次实际测试源：`847ea2e3`。它包含 `ae1ad524` 的 WebKit freeze/readable-summary 修复，以及 `847ea2e3` 的导出 optional-null 修复；本机检出 `main` 的 `2501ddab` 未包含这些变更。
- 普通与 profiling 测试应用是现成的隔离原生 bundle，Worker SHA256 相同，buildId 为 `11e3b97a8ce2e04c`。具体 Host/Worker SHA256 在本机 `binding-*.json` 和 `audit-index.json`。
- 构建选择为 `parquet-development`，只有 `parquet`；Query 取消用该选择的 hold 控制形成取消窗口。未测试开发 `csv` 插件。
- `prisena-demo.parquet`：6000 行、12 Row Groups、15 leaf columns；已有宽表：96000 行、96 Row Groups、128 列、41606740 B。
- 生成测试：TPC-H SF 0.01、8 个 Parquet 输出、约 3.09 MiB。独立 DuckDB 回读：region 5，nation 25，supplier 100，customer 1500，part 2000，partsupp 8000，orders 15000，lineitem 60175；与 UI 一致。补测 SF 0.1 的完成样本：region 5，nation 25，supplier 1000，customer 15000，part 20000，partsupp 80000，orders 150000，lineitem 600572。两个样本均独立回读全部 8 表。
- UI 检查：System / Light / Dark，常规 1440×920，最小 1080×700。没有改变正式应用设置、凭据或跟踪的 fixture。

## 改进项

### F01 · P1 · 生成默认目录名没有跟随 Scale Factor 更新

**性质：** 可重复的状态缺陷。

**观察：** 新建批次的默认名称为 tpch-0.01-…；将 Scale Factor 改为 0.001 后，Dataset 已显示 SF 0.001，Destination 和名称输入框仍为 tpch-0.01-…。普通构建与 profiling 构建均复现。已完成的旧批次仍显示 SF 0.01 是正确行为，不属于这个缺陷。

**影响：** 用户容易把目录名中的规模当成实际数据规模，后续复用或比对样本时发生误判。

**建议：** 让尚未由用户手改的自动名称跟随规模变化；保留用户自定义名称。以新批次草稿为对象，保持已完成批次的冻结信息。

**复核：** 在新批次切换 0.01 ↔ 0.001，检查自动名称；手改名称后再切换，检查手改值保留。

**证据：** `78-normal-generator-stale-name-small.png`；定位：`src/components/generator/GeneratorSidebar.tsx:133；src/generator/useGenerator.ts:168–172`。本机附件在上述留存目录。

### F09 · P1 · 新录制沿用上一次的“已保存”提示

**性质：** 可重复的状态缺陷。

**观察：** 普通构建先导出 S18（46 records），关闭预览；从原生 Help 菜单开始下一份录制。新的预览显示 586 records，尚未导出时仍显示 Capture saved locally.。截图 86 保留了这一状态。测试版本代码在 captureToken 变化时重置 preview/page，却没有清除 message；只有组件内 control() 会清除它，原生菜单路径不会。

**影响：** 用户可能误以为当前录制已经保存，并丢弃还未保存的证据。此次没有丢失记录，随后另行导出了这份新录制。

**建议：** 把保存/复制/取消提示绑定到对应 captureToken；切换 token 时清除旧提示，并防止旧 token 的异步导出结果写入当前录制的提示。

**复核：** 保存 A → 用原生菜单录制 B → 冻结但不导出；B 不显示已保存。随后分别测试 B 保存和取消保存，检查提示始终对应当前 token。

**证据：** `86-outline-current-visual-small.png`；定位：`src/components/workbench/PerformanceCaptureButton.tsx:22–30；测试提交 847ea2e3 的相同代码`。本机附件在上述留存目录。

### F10 · P1 · 主侧栏的 Properties 被 Generator / Connections 遮住

**性质：** 可重复的状态缺陷。

**观察：** 将 Properties 移到 Primary Side Bar，选择 Data generator 后，从真实文件 Overview 点击 Properties，工具没有出现。选择 Explorer 后同一 Properties 立即显示。Connections 处于选中状态时重复出现相同问题。两组检查均关闭了 Settings 和 Performance 模态框，避免把遮罩误判为工具故障。

**影响：** 页面中的 Properties 入口不能完成其承诺的导航；用户需要先切换 Activity，才能查看当前页的身份和证据范围。

**建议：** 让页面的 view.reveal 意图与主侧栏 Activity 展示协调，显示被请求的 Properties；保持纯 Tool Dock 接口、工具身份与布局投影，不在 React 中重建放置规则，也不经 Workspace reducer 移动工具。

**复核：** Properties 在主侧栏时，分别保持 Generator、Connections、Explorer 选中，从文件页和 Page Detail 请求 Properties；工具均应可见，位置和身份保持一致。

**证据：** `178-properties-hidden-by-generator-small.png`；定位：`测试提交 847ea2e3：src/components/workbench/WorkbenchDockHost.tsx:165；src/components/workbench/InspectorWorkbench.tsx:307`。本机附件在上述留存目录。

### F02 · P1 · 查询失败只显示内部代码，而且出现三遍

**性质：** 错误体验。

**观察：** 执行 SELECT * FROM missing_ui_audit; 后，Toast、编辑器下方和 Properties 同时显示 The Worker Job failed: queryPlanningFailed (sql)。画面没有指出可采取的检查步骤。普通构建复现；profiling 中随后 COUNT(*) 成功，先前的 Run 保留。

**影响：** 用户知道失败，却很难判断应该改 SQL、表名还是资源设置；重复提示占据工作区。

**建议：** 用 typed i18n catalog 给出规划失败的可操作提示，例如检查表/列名，并突出当前可用表 data；保留原始代码和已提供的有界诊断作为详细信息。收敛重复提示，遵守现有错误与证据边界。

**复核：** 无效表名失败 → 修改 SQL → COUNT(*) 成功；检查提示、原始诊断、旧 Run 和错误清除行为。

**证据：** `73-normal-query-failure-small.png`；定位：`src/api/formatOperation.ts:186–187`。本机附件在上述留存目录。

### F03 · P1 · Run 标签和页头被 job-handle 占满

**性质：** 导航可读性。

**观察：** Run 标签、面包屑、页头及结果标题都使用长 job-handle。打开多个 Run 后，标签收缩为 R… 或 Run · …，很难辨认执行的是哪条查询。普通构建的单次 COUNT 也显示完整内部编号。

**影响：** 在多个查询和结果之间切换时，需要逐个打开才能辨认。

**建议：** 为展示增加稳定的短名称，例如 Run 1 · COUNT / 完成时间；在详情中保留精确 handle，不改写 SQL 和真实证据，不改变 Run 身份或生命周期。

**复核：** 连续产生三个不同 Run，在 Tab、Quick Access 和结果标题中无需逐个打开即可区分；精确 handle 仍可查看。

**证据：** `69-normal-count-small.png`；定位：`Run 的原生返回内容与 Workbench 展示投影`。本机附件在上述留存目录。

### F04 · P2 · Generator 底部操作区遮挡步骤列表

**性质：** 小窗口布局。

**观察：** 1080 × 700、底部 Panel 可见时，Generate 区域压在步骤列表中间，部分后续步骤或 Destination 内容落到其下方。普通构建最小窗口与 profiling 的最小窗口均观察到。步骤按钮在 AX 中存在，未据此判定输入完全不可达。

**影响：** 四步配置的顺序不清晰，用户需要额外滚动或关闭 Panel 才能更舒服地查看配置。

**建议：** 给步骤内容独立的可滚动区域，把固定操作区留出真实高度；保持四个步骤的标题可辨认，聚焦输入时将其滚动到操作区上方。

**复核：** 最小窗口、Panel 显示/隐藏、明暗主题下，逐步用鼠标和键盘完成四步，检查遮挡和焦点可见性。

**证据：** `77-normal-minimum-generator-small.png`；定位：`GeneratorSidebar 的步骤与 launch 区布局`。本机附件在上述留存目录。

### F05 · P2 · 录制预览难读，60 秒结束会打断当前操作

**性质：** 可观测性工具体验。

**观察：** Observed stage 的内部名称在单词中间折行。预览内容较多时，页头/操作按钮依赖外层滚动。宽表录制满 60 秒后自动打开 Performance 模态框，遮住正在检查的 Schema；这是实际冻结后的 UI 行为，不是 Schema 失去响应。

**影响：** 巡检多页时需要反复处理弹框，读阶段耗时也需要拼接断开的内部名称。

**建议：** 显示友好的阶段名称，把原始 code 保留为次级信息；让预览独立滚动、导出操作保持可见。到时结束可用状态提示引导查看，显式 Stop 后再打开预览；这是一项交互建议。

**复核：** 长列表、两页预览、最小窗口及自动到时结束；检查名称、导出入口和当前页面操作是否被抢占。

**证据：** `05-performance-first-small.png`；定位：`Performance 预览；S09 的 endReason=deadline`。本机附件在上述留存目录。

### F06 · P2 · 简单 COUNT 的 Profile 也很快进入截断告警

**性质：** Plan 证据呈现。

**观察：** 执行后的 Physical Plan 有 6 个算子、189 项指标、127 个序列，显示 3 个 capture warnings，其中两条是相同的 Operator metrics were truncated at 64 items per node.。不完整证据下没有绘制相对耗时条，这是正确处理。

**影响：** 用户首次打开简单查询的 Profile，就要处理多条缺少算子定位的截断说明。

**建议：** 按真实来源关联算子，把同类短缺合并为带数量/定位的摘要，默认突出关键指标。保留每节点预算及所有短缺证据，不凭空补齐比例，不直接扩大采集上限。

**复核：** 简单 COUNT 和多算子查询；检查告警对应的算子、截断数量及相对指标的可用条件。

**证据：** `18-run-plans-small.png`；定位：`Executed Physical Plan 的 Profile 视图`。本机附件在上述留存目录。

### F07 · P2 · 结果区域偏矮，空 Panel 仍占据较多空间

**性质：** 工作区利用率。

**观察：** 1440 × 920 下默认 Run Result 内容区约 186 px，500 行结果同时只能看到少量行。已有 Maximize Panel 功能。切换到生成批次后还出现空的 Move a Tool View here 区域，继续占据底部空间。

**影响：** 读结果或生成配置时，可用视口被空区域及上下文说明挤占。

**建议：** 让结果最大化入口更清楚，允许收起上下文说明；在没有可显示 Tool 的状态下避免留下大面积空 Panel，保留用户布局选择。所有调整经现有 Tool Dock 意图与投影执行。

**复核：** 500 行、宽表、生成页、跨 Tab 切换以及最大化/恢复；保留分页/虚拟化和 Tool 生命周期。

**证据：** `25-run-results-500-small.png`；定位：`Run Result 与 Tool Dock 的展示`。本机附件在上述留存目录。

### F08 · P2 · 资源设置先展示大量身份与解释，控制项沉到下方

**性质：** 设置可读性。

**观察：** Opening & Resources 的高级容量区展示 cohort、revision、ACK、多个容量/使用量说明及技术身份；最小窗口主要视口被说明占据。Refresh Worker resource status 能得到真实 ACK，不属于刷新失败。

**影响：** 理解当前状态和找到要修改的容量项都需要扫描较多技术信息。

**建议：** 先展示容量、当前使用和状态的简洁摘要，保留明确的容量/使用量区别；将 cohort/revision 等精确身份放到可展开详情，保持证据和值完整。

**复核：** 最小窗口、刷新 ACK、无 Worker/Worker ready、明暗主题；检查状态来源和容量语义没有混淆。

**证据：** `36-minimum-dark-settings-small.png`；定位：`Settings / Opening & Resources`。本机附件在上述留存目录。

## 覆盖范围

| 页面 / 工具 | 构建 | 实际检查 | 截图编号 |
| --- | --- | --- | --- |
| 欢迎页 / Explorer | 普通构建 | 真实文件夹选择器；发现本次生成的 8 个文件；打开 nation | 66 / 68 |
| Quick Access / 布局 | 普通构建 | ⌘P 打开和 Escape 关闭；含 Run 的候选；布局弹层 | 67 / 74 / 76 |
| Outline | 普通构建 | Secondary Side Bar 中展开 Schema 并导航到字段详情 | 83–84 |
| Overview / Quick Look | profiling + 普通 | 6000 行 demo、96000 行宽表、25 行 nation 的真实元数据 | 03 / 49 / 68 |
| Schema / 字段详情 | profiling | 嵌套 note 字段；128 列滚动到 c127 | 04 / 07 / 54 |
| Row Groups / Column Chunk | profiling | demo #7 与 note；宽表窗口 0–49 → 50–95，打开 #95 | 08–10 / 57–58 |
| Page Detail / Dictionary | profiling + 普通 | Data Page 的头、来源和解码；vendor_id Dictionary Page；不可用 Physical Entries 明确标记；字节选择与方向键 | 11 / 137–139 |
| Preview / Physical Entries | profiling | Page Preview 0–49 → 50–99；物理条目限制；宽表保留 64/128 列 | 12–14 / 60 |
| Properties / Revision | profiling + 普通 | 文件 / Page 身份、范围、coverage；Revision、来源、Session 与 guards；主侧栏 Activity 遮挡复现 | 15 / 73 / 178–181 / 188 AX / 196 |
| Query / 取消 / 恢复 | profiling + 普通 | COUNT=6000 / 25；500 行结果；错误表名；hold → Cancel → COUNT 恢复 | 17 / 25–30 / 61 / 69 / 73 |
| Run / Plan / Arrow | profiling | 4 个 Plan 阶段；Map / Raw / Profile；真实 Arrow 1 batch / 1 row | 18–24 |
| Generator / 取消 | profiling + 普通 | 四步配置；SF 0.01、0.1 各 8 个真实输出，DuckDB 独立回读全部行数；受控 SF 0.1 取消终态及 staging 清理 | 37–44 / 77–78 / 134–136 |
| Generator / 窗口关闭 | 普通构建 | SF 0.1、8 表任务的 Cancel 控件已出现后关闭所属窗口；输出目录无残留文件或 staging | 190–191 |
| Settings / Appearance | profiling + 普通 | 全部设置类别：Appearance、Query Engine、Opening & Resources、Evidence、Format plugins；搜索空态；真实资源 ACK；三种主题与两种窗口大小 | 31–36 / 150–152 |
| Connections / 挂载 | 普通构建 | 匿名连接创建、详情、本地 Check；挂载新增/编辑/重命名/Forget；连接重命名/删除及取消确认；最后恢复为空态 | 94–104 / 131–133 |
| Portable settings | 普通构建 | 605 B 非秘密配置原生导出；Import 取消及成功导入；Reset all 取消及仅对测试连接执行；最终 0/256 | 105–107 / 193–195 |
| Credential protection | 普通构建 | 隔离 vault：设置主密码、锁定、错误密码拒绝、解锁、改密码、显式确认公开默认 key、Archive/reset；弱保护警告可见 | 108–119 |
| 原生凭据 / Missing | 普通构建 | 空凭据提交拒绝、Cancel、保存随机合成凭据；锁定时 Check 触发原生 Unlock；重置后 Missing 与 Edit Access 指引；录制/日志无测试秘密 | 120 / 124–130 |
| Metadata / Editor Window | 普通构建 | 元数据 SQL 返回 12 行；File Tab 移入原生 Editor、SQL 草稿保留、执行 SELECT 2；从 Editor 停止并导出录制；各 Tab 返回主窗口 | 140–147 |
| Split Tree / Tool Dock | 普通构建 | 两个列；Properties 移入主侧栏；Panel 左/右/底部、最大化与恢复；按实际布局投影检查 | 157–166 / 178–181 |
| Worker 故障 / 恢复 | 普通构建 | 只结束本测试 Host 的 Worker 子进程；连接失效、Retry、Reopen、COUNT=6000；旧 Run 保留；再次 SELECT 37 成功 | 168–171 / 189 AX |
| Performance / Watching | profiling + 普通 | Help 录制、Stop / 60 秒结束；Watching 保存 30 秒快照、原生 Save 取消后保留 Frozen、实际导出、Discard 后继续 Watching | 05 / 51 / 79 / 154–156 |
| Performance / 多窗口 | 普通构建 | 独立第二个拥有窗口不能 Stop、Export、Discard 第一窗口的录制；主窗口仍可原生导出 | 187 AX / S37 |
| 原生 Web Inspector | 普通构建 | WKWebView Console 的 Errors 筛选为空；34 条 warning 保留，含 TAURI callback id 找不到；未清日志或注入 JS | 176 / 182–183 |

## 采样结果

profiling 的 12 段录制中，React actual 最大 14 ms；各段 Workbench update 的 p95（样本足够时）见下表。宽表打开的 Worker execute 为 191.406 ms，其中 capture 为 183.288 ms；宽表有界查询执行为 29.568 ms。S13 的 gridFirstVisible 有 90/122 ms 两个样本，不能把这些边界不同的时间相减当作前端开销。

以下最大值直接来自原始 observed span；median/p95 来自现有 `scripts/perf/analyze.ts summary`。所有 JSON 均可分析，invalid / missingSegments 均为 0。故障注入及后续 S34–S39 的 missingFinal 均为 2；新进程 S40 的 missingFinal 为 0。完整 coverage 字段保留在每份 manifest / audit-index.json，不将缺尾部样本标为完整。

| 录制 | 构建 | records | Workbench median / p95 (ms) | React max (ms) | 主线程延迟下界 max (ms) | localOverflow / rateLimited | closedRealms / missingFinal |
| --- | --- | ---: | --- | ---: | ---: | ---: | ---: |
| S01-profiling-open-schema.json | profiling | 656 | 2 / 3 | 8 | 18 | 0 / 12 | 0 / 0 |
| S02-profiling-document-pages.json | profiling | 900 | 1 / 5 | 9 | 18 | 0 / 0 | 0 / 0 |
| S03-profiling-query-plans-arrow.json | profiling | 768 | 1 / 3 | 7 | 13 | 80 / 0 | 0 / 0 |
| S04-profiling-results-failure-cancel.json | profiling | 1883 | 2 / 3 | 8 | 13 | 248 / 0 | 0 / 0 |
| S05-profiling-settings-theme-minimum.json | profiling | 394 | 0 / 1 | 2 | 5 | 0 / 0 | 0 / 0 |
| S06-profiling-generate-open-query.json | profiling | 657 | 1 / 2 | 3 | 13 | 34 / 0 | 0 / 0 |
| S07-profiling-small-cancel-attempts.json | profiling | 720 | 1 / 2 | 7 | 13 | 2 / 0 | 0 / 0 |
| S08-profiling-small-cancel-too-fast.json | profiling | 320 | 1 / 不可用 | 2 | 5 | 0 / 0 | 0 / 0 |
| S09-profiling-wide-open-schema.json | profiling | 639 | 2 / 3 | 14 | 18 | 0 / 12 | 0 / 0 |
| S11-profiling-wide-schema-row-groups.json | profiling | 833 | 1 / 3 | 12 | 50 | 0 / 0 | 0 / 0 |
| S12-profiling-wide-rg95-preview.json | profiling | 215 | 1 / 不可用 | 7 | 21 | 0 / 0 | 0 / 0 |
| S13-profiling-wide-preview-query.json | profiling | 706 | 2 / 5 | 10 | 40 | 6 / 0 | 0 / 0 |
| S14-normal-connections-vault-sheet.json | normal | 351 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S15-normal-explorer-quick-access.json | normal | 55 | 不可用 / 不可用 | 不可用 | 43 | 0 / 0 | 0 / 0 |
| S16-normal-nation-count.json | normal | 814 | 不可用 / 不可用 | 不可用 | 12 | 0 / 0 | 0 / 0 |
| S17-normal-failure-navigation.json | normal | 527 | 不可用 / 不可用 | 不可用 | 19 | 0 / 0 | 0 / 0 |
| S18-normal-minimum-generator.json | normal | 46 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S19-normal-stale-saved-status.json | normal | 586 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S20-normal-connections-detail-mount.json | normal | 351 | 不可用 / 不可用 | 不可用 | 14 | 106 / 0 | 0 / 0 |
| S21-normal-connections-edit-confirmations.json | normal | 275 | 不可用 / 不可用 | 不可用 | 10 | 0 / 0 | 0 / 0 |
| S22-normal-portable-settings.json | normal | 237 | 不可用 / 不可用 | 不可用 | 6 | 0 / 0 | 0 / 0 |
| S23-normal-vault-master-lock-unlock.json | normal | 211 | 不可用 / 不可用 | 不可用 | 10 | 0 / 0 | 0 / 0 |
| S24-normal-vault-protection-transitions.json | normal | 309 | 不可用 / 不可用 | 不可用 | 11 | 0 / 0 | 0 / 0 |
| S25-normal-native-credential-save-cancel.json | normal | 410 | 不可用 / 不可用 | 不可用 | 8 | 10 / 0 | 0 / 0 |
| S26-normal-credential-lock-reset-recovery.json | normal | 107 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S27-normal-connection-mutations-cleanup.json | normal | 183 | 不可用 / 不可用 | 不可用 | 8 | 16 / 0 | 0 / 0 |
| S28-normal-generator-cancel-control-not-ready.json | normal | 529 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S29-normal-generator-cancel-terminal.json | normal | 247 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |
| S30-normal-dictionary-page-byte-tools.json | normal | 545 | 不可用 / 不可用 | 不可用 | 23 | 0 / 0 | 0 / 0 |
| S31-normal-metadata-detached-editor.json | normal | 677 | 不可用 / 不可用 | 不可用 | 17 | 132 / 0 | 0 / 0 |
| S32-normal-watching-settings-save-cancel.json | normal | 327 | 不可用 / 不可用 | 不可用 | 5 | 24 / 0 | 0 / 0 |
| S33-normal-watching-split-dock.json | normal | 301 | 不可用 / 不可用 | 不可用 | 10 | 24 / 0 | 0 / 0 |
| S34-normal-worker-loss-retry-reopen.json | normal | 506 | 不可用 / 不可用 | 不可用 | 10 | 14 / 0 | 1 / 2 |
| S35-normal-properties-primary-activity-conflict.json | normal | 235 | 不可用 / 不可用 | 不可用 | 9 | 0 / 0 | 1 / 2 |
| S36-normal-multi-window-deadline.json | normal | 14 | 不可用 / 不可用 | 不可用 | 1 | 0 / 0 | 1 / 2 |
| S37-normal-multi-window-owner-isolation.json | normal | 14 | 不可用 / 不可用 | 不可用 | 1 | 0 / 0 | 1 / 2 |
| S38-normal-revision-and-post-worker-query.json | normal | 272 | 不可用 / 不可用 | 不可用 | 11 | 48 / 0 | 1 / 2 |
| S39-normal-portable-import-reset.json | normal | 494 | 不可用 / 不可用 | 不可用 | 23 | 0 / 0 | 1 / 2 |
| S40-normal-revision-visual-confirmation.json | normal | 403 | 不可用 / 不可用 | 不可用 | 5 | 0 / 0 | 0 / 0 |

## 补测结论与可复核文件

- 取消与窗口关闭：`controlled-generation-cancel-check.json` / `generator-owner-close-check.json`；任务已进入可取消状态，再点击 Cancel 或关闭所属窗口，分别检查终态和文件系统清理。
- 原生配置往返：`portable-settings-roundtrip-check.json`；原生导出 605 B 的匿名连接及挂载配置，成功导入，然后仅重置测试连接至 0/256。
- 凭据隐私：`native-credential-privacy-check.json`；输入随机合成凭据期间扫描导出与动作日志，测试秘密匹配为 0。该文件不含秘密值。
- Properties 复现：`properties-primary-activity-check.json`；Generator / Connections 活动下 reveal 不可见，Explorer 下可见。
- 多窗口录制隔离：`multi-window-recorder-isolation-check.json`；另一个拥有窗口的 Stop、Export、Discard 都不可用，主窗口可导出。另一个窗口显示全局 Recording 状态，不据此认定权限泄漏。
- 原生 Console：`native-console-check.json` / `183-native-console-warnings.ax.txt`；Errors 筛选为空，34 条 warning 保留，尚未定位根因。
- 清理：`supplement-cleanup-check.json`；测试应用及 Worker 退出，隔离配置可从本机留存目录恢复，正式配置未改动。

## 限制与下一轮检查

- 这是一次页面巡检与短录制采样，未构成全面压力测试、性能 SLA 或生产 release 构建验收。
- 测试源提交是 847ea2e3；当前检出的 main 是 2501ddab。现成测试应用包含此前录制/导出两处修复。没有修改应用源码，也没有 commit、push 或合并。
- 两份应用均为已验签的隔离 debug 原生 bundle：普通前端与显式 React profiling 前端，使用同一 Worker。没有使用 Browser Mock 来声称 native 通过。
- 构建选择为 parquet-development，只有 parquet；Query 取消借助该选择的 hold 测试控制形成取消窗口。未测试开发 csv 插件。
- 普通构建没有 React profiler 样本；普通与 profiling 录制没有 benchmark comparisonContext，不能用于证明优化收益。
- 数值为观察到的 elapsed 时间；不是 CPU 时间或物理 WebContent 内存，不可将重叠阶段相加。样本少于 20 时 p95 不可用。AX 查找和脚本等待不是应用阶段耗时。
- 录制完整性以每份 manifest 为准：所有导出 invalid / missingSegments 均为 0；Worker 故障注入及后续 S34–S39 的 missingFinal 均为 2，并保留 closedRealms；重新启动隔离测试 Host 后 S40 的 missingFinal / closedRealms 恢复为 0。存在 workerTailUnavailable、afterCutoff、localOverflow / rateLimited；这些缺口均保留，不能声称所有尾部和事件完整。
- WKWebView 的 Errors 筛选未显示错误，但存在 34 条 warning，包含 TAURI callback id 找不到。未清日志或注入 JS；回调生命周期与 Worker 故障后的录制缺口仍值得进一步诊断，尚未证明二者有因果关系。
- Connections / vault 使用隔离测试应用和随机合成凭据，原生 AppKit sheet 输入；Check 是本地准备检查。本轮没有发起真实 S3 Discover / Open / Check Path，也未验证真实网络鉴权或 release 安全门禁；未触碰正式凭据、历史 Keychain 或外部 AWS 文件。
- 本轮覆盖 Data / Dictionary Page、原生 Editor Window、两个拥有窗口及代表 Split Tree / Tool Dock 状态；全部数据类型、错误组合、布局排列、10 分钟 extension / Frozen 到期和资源压力没有逐项穷举。
- Generator 的受控 SF 0.1 取消和所属窗口关闭均已通过；此前短批次完成过快的样本仍按 Completed 保留。此次未运行 SF 1 压力样本，也不将自动化动作间隔当成应用耗时。
- 临时连接最终为 0/256；测试 Host / Worker 已退出，防锁屏辅助已停止。本轮建立的隔离测试 vault 已移入本机忽略目录留存，正式应用配置未改动。
- 截图包含本机路径和测试 SQL，仅作本机审阅；录制 JSON 仍采用原有隐私约束，权限为 0600。

建议先处理 F01、F09、F10、F02、F03，并另行诊断回调 warning 和故障后录制缺口；再处理小窗口与信息密度。若要优化性能，固定同一 fixture/构建/设置与操作序列，分别重复测量冷、热路径，并提供 comparisonContext；本次录制不作为优化前后对照。
