# Claude 研究痕迹与插件架构二轮核查，2026-10-02

基线仍为 `495c8098149d45ef60fe0667f6edaca24b223199`。本轮延续
[首轮架构评估](plugin-architecture-assessment-20261002.md)，重点恢复 Claude 留下的研究结果，
逐项对照代码，并修正首轮遗漏。这里只记录研究和验证，没有实施架构变更。

后续实施见 [分阶段方案](plugin-reliability-plan-20261002.md)。下文的复现结果
保留其研究时点含义；block 身份探针已在修复后改为验证两种场景被隔离，正式回归位于
[`tests/document-block-identity.test.tsx`](../../tests/document-block-identity.test.tsx)。

## 1. 找到的确实是这次分析，而不只是旧提交的署名

在本项目专属的 Claude 会话目录中找到同题请求：

- 会话：`6489ca4e-2457-45ad-8053-06a346480045`。
- 请求记录时间：2026-10-02 **20:42:30，Asia/Shanghai**。
- 请求包含“深度分析现在的插件设计架构、对比知名项目、看看已有调研报告”。
- 21:07:30 的记录收到工作流结束通知。
- 工作流：`wf_157c70bd-395`，任务结果：`wqp60heyk.output`。

本机证据位置：

```text
~/.claude/projects/<repository-key>/
  6489ca4e-2457-45ad-8053-06a346480045.jsonl
    第 3 行：同题用户请求
    第 148 行：工作流结束通知、截断结果、各任务状态

<Claude temporary task directory>/
  6489ca4e-2457-45ad-8053-06a346480045/tasks/wqp60heyk.output
    完整的结构化工作流输出

~/.claude/projects/<repository-key>/
  6489ca4e-2457-45ad-8053-06a346480045/
  subagents/workflows/wf_157c70bd-395/journal.jsonl
    已完成子任务的结果记录
```

读取时完整输出为 **489,591 bytes**，SHA-256：
`1c96609a748cd9ebf33ab13331439fe720773edb827ecb8025f156a109d3d280`。
临时目录不是持久研究归档；本报告保存经核对的结论和证据位置，不复制整份会话或工作流日志。
本轮只提取公开文本、任务状态与结构化研究结果，未使用模型 thinking 内容。

### 完成状态与可信范围

| 阶段 | 留存结果 | 状态 |
| --- | --- | --- |
| 仓库深读 | composition、runtime、Document、Host、frontend、report audit、author journey | 7 个完成 |
| 外部研究 | Zed/Lapce、Tauri、Grafana | 3 个完成 |
| 其他外部研究 | Nushell、DataFusion/ADBC、inspection tools、Figma/Obsidian | 4 个因额度失败 |
| 改进方案综合 | author DX、runtime、presentation、composition | 4 个因额度失败 |
| 总体批评 | completeness critic | 1 个因额度失败 |

共 19 个任务，10 个完成、9 个失败。结果中的 `proposalSets`、`survivors`、`contested`、
`refuted` 都为空，`critic` 为 null。**工作流结束不等于完成了建议综合与反证。**
读取时未发现对应的最终综合答复。

Claude 的 `read:report-audit` 明确以首轮两篇报告为输入，并核对了代码锚点。
因此结论重合不能直接当作两份完全独立的研究；其新增事实和反证需要逐项检查。
结果里的 `verified: true` 也只是原 reader 的标记，不代替本轮验证。

## 2. 历史痕迹：哪些问题早已发现，哪些选择后来改变

Git 中也有明确的 Claude coauthor 记录，但应与本次未完成研究分开：

| 历史变化 | 提交 | 可确认范围 |
| --- | --- | --- |
| 撤除 integration targets、CI、旧 package conformance/driver | `ba586c91`，PR #511 | 提交有 Claude Opus 5.5 coauthor；这是有意的快速开发取舍 |
| ADR-0155 与 P0–P5a 简化 | `0d08cc30`，PR #512 | 提交有 Claude Fable 5.1 coauthor，包含设计分析和实施 |
| P8 插件指南与 retirement 收敛 | `6e41c02c`，PR #517 | 同样有 Claude coauthor |
| 恢复 Document 迁移中被压平的呈现 | #519–#523 | 提交说明记录了图标、层级、typed values、bytes、tree table 等恢复 |

`plugin-architecture-mature-projects-20260926.md` 首次加入的 `a1effd08` 和主线 `9e0b7266`
没有 Claude trailer；后续带 Claude coauthor 的提交只改过其归档链接。
不能据此把原文作者确定为 Claude，更不能靠文风归因。

两处值得修正首轮分析的历史定位：

1. **真实进程测试曾经存在，后来被主动移除。** 当前缺口不是团队从未考虑，而是 #511 的取舍；
   重建验证资产应优先沿现有本地 native workflow，不能擅自恢复新的 integration target 或 CI。
2. **Host 长期保留增长已有历史实测。** 9/26 验收记录的 candidate Host footprint 在 closed batches 后
   为 415.6 → 496.5 → 577.0 MiB，并明确关联 `delivered_results` 保留到 owner teardown。
   这不是本轮测量，也不能当作当前版本的数值。
   [历史证据与 S06 deferred](parquet-plugin-sdk-acceptance-20260926.md)（约 L230）。

## 3. 最重要的新问题：观察失败被处理成任务结束

Claude Host reader 提出的 **单次 PollJobs 超时** 值得排在近期验证首位。本轮确认了完整代码路径：

1. [`operation.rs` L1739–1752](../../crates/prisena-format-plugin-host/src/operation.rs)：
   RPC timeout 返回 `ControlTimeout`，此路径本身不 fence 连接。
2. [`host.rs` L2657–2669](../../crates/prisena-core/src/host.rs)：将错误向调用方返回。
3. [`job_events.rs` L361–364、L297–301](../../src-tauri/src/job_events.rs)：
   watch 将读失败变成终态 `failed`，随后移除该 Job 的观察项。
4. [`nativeInspectorApi.ts` L1219–1235](../../src/api/nativeInspectorApi.ts)：
   Query finally 删除 active entry，普通取消入口随后返回 `notRegistered`。

但 RPC 观察超时不会自动取消 Worker 的原 Job。由此可能出现：

```text
Worker 仍执行 Query
        │
Host 本次 PollJobs 超时 ──→ WebView 收到 failed
        │                         │
Job 继续占用 Session Query 配额     active Query 和常规取消入口被清除
        │
之后成功，但原观察者已退出，结果无人领取
```

这不是“没有 exactly-one terminal”这么简单：当前事件合同允许 Host 无法继续跟踪时结束事件流。
问题是 **观察通道的一次可恢复失败，被当成整个任务不可再跟踪**。
应分清执行状态、观察状态和 epoch 状态。

**建议。** 对连接仍 live 的超时做有界重读/恢复跟踪，维持取消入口；不重新 submit，不自动重放 Generate。
owner 关闭、权限撤销、协议损坏、epoch loss 仍按各自终局语义处理。
若重读仍无法确认，明确表达 outcome unknown 并保留可用的收敛路径，不能伪造 Worker terminal。

**所需验证。** 故障注入“第一次 PollJobs 超时、第二次成功、连接始终 live”：
只提交一次、保持可取消、最终只有一个终态、无孤立执行和未收敛结果。
本轮是源码链路确认，尚未注入该故障或声称实机复现。

## 4. 跨栈身份应覆盖真实语义差异，不能只泛谈旧二进制

首轮已说明 BUILD_ID 只 hash contract crate。本轮找到现成的具体组合：

- [`default.json`](../../build-configs/default.json) 不启用 `testControls`。
- [`parquet-development.json`](../../build-configs/parquet-development.json) 启用该选项。
- `query-test-controls` 不进入 BUILD_ID，也不作为这组构建的 catalog 语义差异。
- 同一句 `/* prisena-test:fail */ SELECT 1`，开发构建主动失败，正常构建把它当普通 SQL 注释。
  [`query_engine.rs` L160、L487](../../crates/prisena-default-worker/src/query_engine.rs)，
  [`host_query_tests.rs` L906、L944](../../crates/prisena-default-worker/src/host_query_tests.rs)

这是**相同契约身份可能对应不同执行行为**的具体例子，不是已经发现发布包混配。
正常构建脚本仍会按选定配置重建 Worker。

下一步应补 default/development 混配测试，明确 product/test flavor 是否属于启动必须匹配的语义。
不应恢复 receipts、全文件 artifact hashing 或第二套无目标的 fingerprint。

同样应准确区分两种隔离：

- Host 对已经拿到的 description JSON 可以拒绝一个无效 plugin entry，保留合法 peers。
- Worker `describe_worker()` 使用 `collect::<Result<Vec<_>, _>>()?`，任何 adapter assembly 错误会令整个
  `--describe` 失败；运行时每插件进程隔离无法挽救这个应用启动前阶段。
  [`lib.rs` L260–272](../../crates/prisena-default-worker/src/lib.rs)

本轮执行现有 `description::tests::invalid_plugins_are_refused_without_hiding_valid_peers`，1 项通过；
它只证明第一层。当前只有一个产品插件，整批描述失败不必立刻改成复杂降级，但文档中的保证不能混用。

## 5. Document 的下一处深层问题是 block 身份

ADR-0155 后，#519–#523 恢复了大量呈现能力。这说明泛化降低了 Workbench 的格式分支，
也把一些复杂度移到了公共 Document 协议。支持新格式的成本取决于其证据能否用现有语法表达。
typed ratio、sort order、bytes 等多数是合理共享语义，不能仅凭代码量增加判定失败。

更具体的缺口在于：**Page 已能整页替换和完成 detail，block 却仍以数组位置作为身份。**

- renderer 的 React/custom keys 和 rows lookup 使用 `pageId/index`。
  [`DocumentRenderer.tsx` L279](../../src/components/document/DocumentRenderer.tsx)，
  [`documentState.ts` L45](../../src/workbench/documentState.ts)
- page-loaded 替换页面时没有对应检查/失效所有旧 inline rows。
  [`workspaceReducer.ts` L563](../../src/workbench/workspaceReducer.ts)
- Parquet 的 detail 确实会插入块、改变后续位置。
  [`parquet_document.rs` L2758、L2807](../../crates/prisena-default-worker/src/parquet_document.rs)

本轮已用真实生产 validators 和 Workspace reducer 复现两个合同反例：

1. A 的 rows 已返回 → 整页交换 A/B → B 继承 A 的 rows，移动后的 A 没有 rows。
2. A 请求 pending → 整页交换 A/B → A 的旧响应返回 → 同样错误地出现在 B 的位置。

两版合成 Document 均通过生产 validator；结果绑定按照 renderer 实际采用的
`documentRowsKey(page.id, index)` 查找。使用已解码 CSV fixture 提供合法 Arrow window，
添加明确的 synthetic note，不调用 Worker、不伪造 native evidence。

[可复现探针](plugin-architecture-claude-block-identity-probe-20261002.ts)：

```sh
bun docs/research/plugin-architecture-claude-block-identity-probe-20261002.ts
```

修复前两个输出均为 `reproduced: true`，证明研究时点的缺陷；后续实施把探针转换为
修复验证，当前应输出 `reproduced: false, fenced: true`。它不是新增的 integration-test target。

**范围限制。** 当前 Parquet 的相关 rows 主要走 Preview，Preview 有 `sameOperation` 匹配，
所以不能把这一泛化缺口描述成已经发生的 Parquet 串数据。
[`useInspectionSessionIO.ts` L469](../../src/workbench/useInspectionSessionIO.ts)

建议据此选择稳定 block id 或 operation identity；在页面替换时清理不再匹配的缓存，
并把这两种时序转成修复时的正式负例。
这比继续扩张一批样式字段更值得做。

## 6. 已实测的工程约束缺口：bare native import 漏检

Claude 关于 import gate 的这个发现成立，并已用临时 fixture 调用**当前检查器**复现：

```text
plugin import "@tauri-apps/api/core"       → []（未报告问题）
plugin import "../../api/formatOperation" → reports raw native API violation
```

原因是 `resolveLocalSource` 对 bare package specifier 返回 null，调用方直接跳过。
[`check-plugin-import-boundaries.mjs` L99–104、L159–160](../../scripts/ci/check-plugin-import-boundaries.mjs)

测试只让静态检查器读取合成代码，没有执行 `invoke` 或触碰 native authority；临时 fixture 已清理。
这是“插件只能使用传入的 scoped reads”工程规则的漏检，**不是已绕过 Host 授权，也不是同 WebView 的安全沙箱漏洞证明**。

可小幅修正为显式检查禁止的 bare native 包路径，并增加正反例；不需要引入 iframe 或第三方插件沙箱。

## 7. 保留增长应加入 Preview，而不只测连续 Query

首轮主要举 Query/Run 的例子。本轮发现常见 Preview 翻页也走相同结果保留路径：
[`nativeInspectorApi.ts` L1106–1129](../../src/api/nativeInspectorApi.ts) 每次 rows 读取创建并 claim Job；
Host acknowledgement 保留 delivered result，前端则只保存替换后的当前 window 或有数量限制的 windows。

因此下一次资源基准应包含：同一 Preview 连续翻页后前端只剩一个窗口，Host 是否仍保留历史页；
关闭 File/Run、Latest 引用、Worker loss 与 Window teardown 分开计数。
这比笼统讨论“加缓存上限”更容易确定需要哪一种 release interface。

## 8. 作者成本：先共享重复机制，再考虑更大的 SDK

Claude 统计了多处 Function 名字重复，也发现 Session 状态分散。但不应把每个重复引用都看成缺陷：
Document 页面引用 Function、测试引用 Function 是正常使用；声明与分派各自维护同一关联才是漂移风险。

Session 的四份状态也不是同一件事：runtime 管授权/publication，adapter 管格式对象，
SessionAdmission 管保留额度，AdapterSet 管分派。直接合成一张表会破坏这些职责。

更具体且有两份真实 adapter 支持的抽取方向是：

- 小型 `SessionStore<T>`：owner-aware lookup、admission reservation、幂等 release。
- bounded Document helpers：UTF-8 有界文本、带 byte budget 的 row collector、准确的 truncated coverage。
  当前 CSV 与 Parquet 已分别实现这些机制；共享 `document_support` 主要在末端 validate/encode。
  [`csv_adapter.rs` L499、L527](../../crates/prisena-default-worker/src/csv_adapter.rs)，
  [`parquet_document.rs` L125、L1426](../../crates/prisena-default-worker/src/parquet_document.rs)，
  [`document_support.rs` L39](../../crates/prisena-default-worker/src/document_support.rs)

manifest schema/doctor、typed operation builder 都是后续可选作者工具；先测它们能否减少同步维护点，
不能把二者当作必须一起建造的新平台。进一步核查见
[作者路径核查](plugin-architecture-claude-authoring-verification-20261002.md)。

## 9. 更贴近当前架构的外部对照：Grafana

接受 Claude 对首轮选材的一个批评：IDE/基础设施插件生态占比过大。
本轮重新查阅了 Grafana 官方资料和 proto：后台插件通过子进程 gRPC 协作；查询结果提供 data frames，
协议支持 Arrow 编码，并保留 error/status/errorSource。
[backend system](https://grafana.com/developers/plugin-tools/key-concepts/backend-plugins/)，
[backend.proto](https://raw.githubusercontent.com/grafana/grafana-plugin-sdk-go/main/proto/backend.proto)

这比只比较插件市场更贴近 Prisena。可借鉴的是高层作者 interface、数据结果合同、失败来源与资源实例生命周期。
Grafana 也明确建议作者通过 SDK，而非直接针对底层协议开发。
[官方协议说明](https://grafana.com/developers/plugin-tools/key-concepts/backend-plugins/plugin-protocol)

但不能据此要求更换传输：Prisena 已有 Arrow、control/bulk 分 lane 和背压。
也不能因为 Grafana 有 streaming 就立刻把 Host 150 ms PollJobs 改成推送；
先修正观察失败的收敛语义，再测排队、执行、poll lag 的真实占比。
Zed 的 Wasm 扩展可以作为未来不受信插件的参考，当前可信静态插件不因此需要 Wasm。
[Zed 官方开发指南](https://zed.dev/docs/extensions/developing-extensions)

## 10. 原始分析必须过滤的结论

| Claude reader 的说法 | 本轮判断 |
| --- | --- |
| row-groups/page-introspect 没有 Host API 覆盖 | 不成立。`host_query_tests.rs:552–605` 通过 Document descriptors 间接执行，literal grep 漏掉了调用 |
| detail-completed page 无法分页 | 不成立。`useInspectionSessionIO.ts:228–240` 分页直接使用 block.more/previous |
| custom renderer 的 rows 不受 Query-running 限制 | 不成立。`useInspectionSessionIO.ts:573` 有显式拒绝 |
| 新插件必须手改 frontend-selection profile | 过强。已有 `PRISENA_EXTENSION_PROBE_CONFIG` 接入口；详见作者路径核查 |
| 每个插件必然要修改 shared i18n | 过强。新产品 copy 通常要加 keys，但可以复用现有合法 keys；原指南已声明这个条件 |
| query feature 关闭就能得到无 DataFusion 构建 | 不能这样理解。`query = []` 控制能力，DataFusion/`prisena-query` 仍是非 optional 依赖；这不是 Query gate 没生效 |
| CSV 仅扩展名 recognition 是格式验证漏洞 | 不成立。当前契约明确 recognition 只是候选识别，Open 才验证内容 |
| 源码/协议行数多，说明应再大幅删架构 | 证据不足。先分辨必要的生命周期/授权与可消除的作者重复 |

## 11. 调整后的优先级与本轮验证

1. **近期正确性验证**：PollJobs 暂态失败、取消入口保留、任务收敛；block 重排与异步结果身份。
2. **低成本工程修补候选**：bare native imports 的 gate 负例；准确说明 build flavor / identity 与 description failure scope。
3. **资源生命周期**：把 Preview 翻页加入既有 retention 问题的 baseline，随后设计结果所有权与 release。
4. **作者体验与协议可维护性**：bounded Document helpers、诊断保真；有真实收益再做 typed registry。
5. **性能实验**：Query executor、projection 计算、poll lag；不预设改框架或推送协议。

本轮已执行：

- Host description 的 peer isolation 单元测试，1 项通过。
- 当前 import-boundary 检查器自带测试，12 项通过；这些用例没有覆盖本轮复现的 bare native import。
- 临时 fixture 对当前 import checker 的正反例，确认 bare native import 漏检。
- 合法 synthetic Document 的整页重排探针，两种时序均复现 rows 身份错绑；脚本保留在本目录。
- Git 历史、工作流任务状态和源码逐项核查。

未执行真实 Worker 故障注入、当前版本 footprint baseline 或 native UI 验收；
旧测量、源码推论、synthetic 复现与真实产品故障应始终分别标记。
