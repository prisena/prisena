# 当前插件架构评估与成熟项目对照，2026-10-02

本报告基于 `495c8098149d45ef60fe0667f6edaca24b223199` 的源码、当前
[插件契约](../PLUGINS.md)、[构建契约](../BUILD.md) 和
[ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)。
外部资料于 2026-10-02 查阅；详细对照和来源见
[外部项目研究](plugin-architecture-external-comparison-20261002.md)。
这是研究建议，不是已批准的实现计划、新的 ADR 或本次 native acceptance。

后续已找到同日 Claude 分析的原始工作流结果，并完成
[二轮核查](plugin-architecture-claude-followup-20261002.md)：补充观察失败的任务收敛、
Document block 身份的 synthetic 复现，以及原分析中的误报和历史取舍。

## 结论

当前方向适合 Prisena：**仓库内可信插件、静态组合、一个 Worker 二进制、每插件一个进程，
以 Inspection Document 和 TableProvider 作为主要扩展接口。** 不建议再次重写插件系统，
也没有证据支持恢复独立插件包、receipts、动态安装或通用服务容器。

最有价值的下一步是提高已有接口的完整性：

1. 让结果保留的所有权、累计成本和释放时机一致。
2. 用真实 Worker 进程验证目前由分散单元测试与人工 native 流程共同承担的契约。
3. 保留可诊断的失败信息，减少跨层转换造成的信息丢失。
4. 消除 Quick Look 导航及常量的跨语言重复定义。
5. 将 custom block 的错误影响范围缩到该块。

构建身份覆盖范围、retained projection 的计算成本和 Query executor 的并行性值得进一步处理，
但应分别按“契约准确性”和“性能实验”推进，不能先假定需要新的架构。

## 1. 实际架构：哪些地方已经足够成熟

### 1.1 编译时组合与运行时执行分开

```mermaid
flowchart TB
    Manifest[plugin.json] --> Generate[声明校验与注册生成]
    Select[build-config] --> Front[选中的前端贡献]
    Select --> Binary[一个 prisena-default-worker 二进制]
    Generate --> Front
    Generate --> Binary
    Front --> UI[Workbench / Document / Run]
    UI --> Host[原生 Host：授权、句柄、监督、结果]
    Binary -. 按插件启动 .-> Parquet[Parquet 进程：Runtime + Adapter]
    Binary -. 开发选择 .-> CSV[CSV 进程：Runtime + Adapter]
    Host <-->|私有 control / bulk gRPC lanes| Parquet
    Host <-->|私有 control / bulk gRPC lanes| CSV
    Parquet --> Leaf[Parquet / DataFusion / Generator]
    Parquet --> Evidence[Document + Arrow IPC]
    CSV --> Evidence
    Evidence --> Host
```

必须区分四件事：

- **一个二进制不等于一个进程。** 每个插件有自己的、跨 Window 共享的进程，按首次授权操作启动。
- **进程隔离不等于恶意代码沙箱。** 前端贡献与 Workbench 在同一 WebView；Worker 也没有 OS sandbox 保证。
- **静态声明不等于现在可调用。** Hello、epoch、实时 capability directory、Session producer 一起决定 Callability。
- **WebView 不轮询 Job，不等于内部没有轮询。** WebView 用 Channel 接收终态；原生 watch 仍每 150 ms 按 Window 批量 PollJobs。

这些都是当前实现，而非本报告提案。[PLUGINS，运行模型及生命周期](../PLUGINS.md#native-lifecycle)

### 1.2 模块职责划分合理

| 模块 | 调用方需要掌握的 Interface | 被隐藏的 Implementation | 评价 |
| --- | --- | --- | --- |
| 声明与生成 | 身份、capabilities、Functions、recognition、entry points | 双端注册、编译选择、合法性校验 | 避免每次扩展手工维护多张格式表 |
| Host | Window/Session/Job 句柄和有界请求 | 路径授权、凭据获取、启动、epoch、提交去重、回收 | 有实际 Depth，不能因复杂就删除 |
| Worker runtime | operation catalog、adapter、frozen policy | 调度、取消、drain、结果领取、退休水位 | 共享机制集中，减少 adapter 各写一套 |
| Query | Session 对应的 TableProvider、Revision、guard | 只读 SQL、规划执行、指标、取消、Arrow 编码 | 当前最值得保留的深模块 |
| Inspection Document | 有界 pages / blocks / links / operations | 页面、Outline、Properties、Preview、通用渲染和导航 | 使新格式真正获得现成功能 |
| 插件前端 | custom block renderer 和 SQL defaults | Workbench 状态、Session/Tab 生命周期、通用 Run | Interface 明显比旧架构更小 |

直接证据：[`adapter.rs`](../../crates/prisena-default-worker/src/adapter.rs)，
[`documentPlugin.ts`](../../src/formats/frontend/documentPlugin.ts)，
[`documentState.ts`](../../src/workbench/documentState.ts)，
[`format-plugins.ts`](../../scripts/format-plugins.ts)。

这里的好设计不在于 trait 数量多，而在于插件作者不用再学习并重写 Query 执行、Run 呈现和原生生命周期。
DataFusion 本身也以 TableProvider、ExecutionPlan 和 RecordBatch stream 分担数据源与引擎职责；
Prisena 在 TableProvider 处接入是合理的 seam。
[DataFusion 官方说明](https://datafusion.apache.org/library-user-guide/custom-table-providers.html)

### 1.3 CSV 是真实的泛化证据，但证明范围要准确

CSV declaration 没有 `frontend`，仍通过相同的 Document、Preview、Query 路径工作。
新格式的核心编辑面是 declaration、adapter、Cargo feature、build selection；必要时才增加
schema registration、图标、i18n、fixtures 和 custom renderer。
[CSV declaration](../../plugins/formats/csv/plugin.json)，[新增格式流程](../PLUGINS.md#how-to-add-a-format)

这证明接口不再要求“第二个格式假扮 Parquet”。它还没有证明任意第三方、任意查询引擎、复杂插件依赖图或热替换可用；
当前产品也不需要这些保证。Query 的 DataFusion 绑定是明确的产品选择，不应为了抽象完整性再包装一套通用查询引擎接口。

## 2. 与成熟项目比较：借鉴机制，同时保留范围差异

| 对照 | 一手资料中的机制 | 对 Prisena 的启发 | 不宜直接移植 |
| --- | --- | --- | --- |
| VS Code | 声明式贡献、按需激活、Extension Host；扩展测试可在真实 Extension Development Host 中运行 | 当前静态声明/启动分离正确；补真实运行载体的自动验证 | 插件市场、独立升级、完整 VS Code API 面积 |
| LSP | 初始化能力协商、可选动态注册；取消请求后原请求仍需要响应 | 明确声明、实时能力和终态的不同含义；当前取消等待 drain 是优点 | 动态注册和跨版本兼容矩阵不应变成当前必需品 |
| Terraform / go-plugin | Core 与 provider 通过 RPC 协作；框架隐藏协议与服务细节 | 保持 Host 不懂格式、adapter 不懂传输；明确协议身份与实现身份 | provider 独立分发、版本求解与依赖安装体系 |
| DuckDB | 支持静态及动态扩展；in-tree extensions 与主程序一起演进 | 静态、同步发布不是落后，符合当前仓库所有权 | 动态加载的 ABI、签名分发与自动安装成本 |
| IntelliJ | 资源绑定到父 Disposable 与最短适当生命周期 | 按真正的 Run/Session/Window 所有权释放结果 | 为此引入通用 DI 或可热卸载插件平台 |

来源：[VS Code Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host)、
[VS Code 测试](https://code.visualstudio.com/api/working-with-extensions/testing-extension)、
[LSP 3.17](https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/)、
[Terraform 架构](https://developer.hashicorp.com/terraform/plugin/how-terraform-works)、
[go-plugin](https://github.com/hashicorp/go-plugin)、
[DuckDB release cycle](https://duckdb.org/docs/current/dev/release_cycle)、
[IntelliJ Disposer](https://plugins.jetbrains.com/docs/intellij/disposers.html)。

不能按“功能数量”评判插件架构。Prisena 的扩展单位是可信的格式能力；VS Code 的扩展单位是独立发布的应用功能。
后者更多的兼容与安装机制，有相应的生态需求，也有维护成本。

## 3. 优先改善：结果保留的生命周期与累计资源成本

**事实。** Host 的 `delivered_results` 是 Window 状态中的 Vec。Open attach 和成功 ack 都会登记结果；
正常清理在 Window teardown。文档明确：关闭最后一个 Session 引用不等于清空已交付结果，自动 eviction 尚未实现。
[`host.rs` L1194、L3653、L3770、L4190](../../crates/prisena-core/src/host.rs)，
[结果保留契约](../PLUGINS.md#results-acknowledgement-and-retirement)

**已有保护。** 单次结果有 byte bound；未领取结果有期限与池限制；Worker Session 有
[`SessionAdmission`](../../crates/prisena-default-worker/src/session_admission.rs)；
前端已有 [`pluginRetention.ts`](../../src/workbench/pluginRetention.ts) 及对应测试。
因此“系统没有内存限制或没有观测”是不准确的。

**剩余问题。** 单个响应有界，并不能约束一个长期运行 Window 累计领取的结果。
用户不断 Query、关闭旧 Run，再继续 Query，前端引用可能已释放，Host 仍合法地保留每次结果。
这是当前契约允许的保留增长，不是本次实测出的泄漏。

Document 又有不同的观测盲区：128 个 deferred pages、4,096 个 outline nodes、每 Tab 8 个 rows windows
限制了数量，但现有 retention recorder 主要统计 Query Run，未覆盖 Document pages、outline、rows 和 Quick Look accounts。
[`documentState.ts` L23](../../src/workbench/documentState.ts)，
[`pluginRetention.ts` L55、L98](../../src/workbench/pluginRetention.ts)

**建议分两步。**

1. 先补可验证的账本：Host delivered count/encoded bytes，前端 Document/rows 的数量与编码字节，Worker retained account。
   编码字节不冒充 JS heap 或 RSS，也不能把共享引用重复计为实际分配。
2. 再设计显式结果所有权：Run Tab、Latest Run、Editor Window 的引用结束后，Host 有幂等 release；
   尚被引用的不可变 Run 在 Worker loss 后仍可读。若需要总预算，先定义达到预算时拒绝新保留、提示或淘汰的产品语义。

这里借鉴的是 IntelliJ 的生命周期思想，不能简单做“关 Tab 就 delete”：Latest Run、detach 和跨 realm 的引用也必须计入。
[IntelliJ 官方资源生命周期](https://plugins.jetbrains.com/docs/intellij/disposers.html)

**验收。** 重复 Open/Query/close 后，逻辑引用数与 native retained bytes 回到应有稳态；
仍打开的 Run、Latest Run、detached editor 及 Worker loss 的证据保留不回归。先测实际 plateau，再设回归阈值。
成本中到高；修改已交付结果保留语义需要同步当前合同，不能作为未经讨论的缓存优化悄悄实现。

## 4. 优先改善：真实进程验证与可复用契约测试

**事实。** 当前有大量有效测试。`host_query_tests.rs` 使用真实 adapter、双 Unix stream、gRPC runtime 与 Host Workbench，
但在进程内组装；该文件 L3–11 明确跳过 process spawn 与 startup Hello。
其他单元测试覆盖各自机制，但未自动跑完整真实二进制生命周期。
[`host_query_tests.rs`](../../crates/prisena-default-worker/src/host_query_tests.rs)，
[PLUGINS 的自动验证边界](../PLUGINS.md#checks)

**风险场景。** 二进制位置、FD inheritance、清空环境、启动同时取消、一个 lane 断开、进程组回收等问题，
即使各模块单测通过，也可能在真实组装时出错。这是验证覆盖的空隙，不是当前已重现故障。

**建议。** 将已有 native acceptance 的关键场景做成可重复本地 smoke 命令：

- `--describe` → 正常 spawn/Hello → Open → Query → ack → shutdown/reap。
- 多 Window 首次使用同一插件只产生一个进程；不同插件互不混用 Session/epoch。
- 在启动不同阶段取消；结果 pending ack 时关 owner；lane loss 后 Retry 产生新 epoch，旧 Session 不重绑。
- 有界错误、源码 revision drift、结果拒绝后 discard、重复 release、retirement 越过 ledger ceiling。

保留单元测试作为主要测试面，先扩展现有本地 native 检查和单元测试辅助设施；
不要因本建议直接恢复仓库明确移除的 integration-test target 或 CI workflow。
VS Code 值得借鉴的是“在真实 Host 里验证扩展”的方法，而不是照搬它的测试运行器。
[VS Code 官方扩展测试](https://code.visualstudio.com/api/working-with-extensions/testing-extension)

进一步把通用测试场景与插件私有 fixture/合法请求/结果断言分开：前者验证生命周期，后者解释 evidence。
新增插件提供一个 test driver 即可参与相同矩阵，不让 Host 测试不断增加格式 switch。
成本中；收益是以后每次修改运行时都能更快得到可信反馈。

## 5. 优先改善：错误跨层之后仍应可诊断

**事实。** Query 内部保留了带说明的 `QueryFailure::Planning(String)` / `Execution(String)`，
但向 adapter failure 转换时使用 `Planning(_)`、`Execution(_)`，主要剩下
`queryPlanningFailed:sql` 或 `queryExecutionFailed:datafusion`；source guard 可补源失败原因。
[`query_engine.rs` L105、L226、L256](../../crates/prisena-default-worker/src/query_engine.rs)

retained projection 另走 RPC error 通道。运行时把 adapter failure 放进 Status 文本，
Host `map_rpc_status` 主要按 gRPC Code 映射，私有失败 code/subject 的区分随之丢失。
[`job.rs` L3959](../../crates/prisena-format-worker-runtime/src/job.rs)，
[`operation.rs` L2101](../../crates/prisena-format-plugin-host/src/operation.rs)

**影响。** 拼错列名、SQL 语法错误、只读规则拒绝、引擎执行失败，对用户和开发者应有不同且可操作的解释。
只有稳定粗粒度 code，利于协议治理，却不足以说明如何修正输入。

**建议。** 设计一个小而有界的诊断模型：稳定 code、stage、受控说明、可选 SQL location、correlation id。
领域失败在 Job 和 retained projection 路径中一致表达；传输失败仍与领域失败分开。
既不直接转发任意异常、credential、路径或 stack，也不在安全过滤时把有用上下文全部丢掉。
引擎或源提供的证据说明不应被前端翻译改写；静态 UI 解释进入 i18n。

**验收。** 不存在列、无效 SQL、禁止写语句、源 revision 变化、projection 拒绝分别有稳定 code 和可操作原因；
超长诊断受界限约束，敏感内容不进入性能日志。这会改变跨栈 payload，应按 Rust → wire generation → frontend → native smoke 顺序实施。
成本中，直接改善实际使用体验。

## 6. 中优先：让 Worker 唯一定义导航，生成共享常量

**事实。** Quick Look 前端既做布局，也重建页面寻址：FNV-1a schema field hash、page id、breadcrumb 和
`parquet.column-chunks` / `parquet.pages` / `parquet.schema` 的请求。
Rust `parquet_document.rs` 同时定义这些页面。
[`parquetQuickLook.tsx` L43–118](../../src/formats/frontend/parquetQuickLook.tsx)，
[`parquet_document.rs` L479](../../crates/prisena-default-worker/src/parquet_document.rs)

[`quick-look-parquet.test.tsx`](../../tests/quick-look-parquet.test.tsx) 已有 recorded payload parity，
本次未发现错误跳转。但改页面身份时仍需要作者知道并更新两份实现；generated wire types 不能自动消除此类语义重复。

**建议。** Quick Look 的有界 payload 返回 Worker 生成的 `PageDescriptor`，或去重 descriptor table 加 reference。
前端负责图形与交互，直接调用现有 `openLink`；不再计算 native 页面身份。
不能给每个 cell 重复塞完整 descriptor，需继续满足 payload bounds。

同类小改进是 [`DOCUMENT_BOUNDS`](../../src/formats/frontend/documentModel.ts) 的生成：
目前 TS 手写数值，测试通过正则解析 Rust 常量验证一致性。
[`inspection-document.test.tsx` L208](../../tests/inspection-document.test.tsx)
可以由已有 wire 导出流程产生前端所需常量，消除正则对 Rust 源码表达式的依赖。
两端仍需执行自己的边界校验；要减少的是规则重复维护，而不是取消防御性校验。

**验收。** 改 Worker page naming 只需要更新一处实现和重录证据；前端仍能联动 Outline、pointer 和 drill；
不存在重复手写 hash。成本中。常量导出成本较小，可单独做。

## 7. 中优先：custom block 的错误只影响该块

**事实。** `DocumentRenderer` 直接调用已注册的 `render(...)`。
unknown kind 有局部 unavailable fallback，renderer 抛错则由更外层 Workbench surface boundary 捕获。
[`DocumentRenderer.tsx` L847](../../src/components/document/DocumentRenderer.tsx)，
[`WorkbenchSurfaceBoundary.tsx` L59](../../src/components/workbench/WorkbenchSurfaceBoundary.tsx)

因此不能说“一个插件错误会打崩整个应用”；现有隔离已经保住其他 surface。
不过同页其余正常证据可能随整个 File surface 被替换成错误页。

**建议。** 在 custom card 外加入独立 error boundary，以 producer、blockKey、kind 组成 reset identity。
让 renderer 在独立 child 中执行，才能捕获该调用与子树的 render 异常；简单在同一父函数的 JSX 外包壳不足以捕获先执行的函数错误。
重试只重建呈现，不重新 Open、不 replay Job。

**验收。** synthetic renderer 同步抛错时，相邻 metadata card、Properties 和导航仍可用；
局部重试不重复源读取，异常原文不泄露。这是低到中成本的稳健性改善。
它不能阻止同步死循环，也不是 hostile-code sandbox。

## 8. 应精确描述：BUILD_ID 的保证范围

[`contract/build.rs` L42–74](../../crates/prisena-format-plugin-contract/build.rs) 只 hash contract crate
自身的 `Cargo.toml`、`build.rs`、`src/`、`proto/`。它没有覆盖整个 `prisena-model`、adapter、
runtime、前端、workspace lockfile 或 build selection。

因此，源码中“旧 Worker 不会有相同 identity”的表达不能推广为任意旧二进制：
只改 Document/private payload 或 adapter behavior 而 contract crate 不变时，identity 不变；
若 operation catalog 也不变，Hello 的相等检查无法区分这种修改。
AJV/类型校验仍可能在结果阶段拒绝不兼容数据，但它解决的是结果验证，不是发布物一致性。

这不是密码学碰撞，也不是应恢复 receipts 的理由。
ADR-0155 明确把正常构建的新鲜度交给 Cargo，并接受移除旧 package 的一致性验证。
[ADR-0155 的权衡](../decisions/0155-simplify-to-one-format-generic-plugin-path.md#consequences)

**建议先做小事。** 在命名、说明和测试里将其定义为 contract-source identity。
明确开发启动命令先执行 Worker build，以 Cargo freshness 保证源码对应的产物；
发布包应在同次构建中配对产出 Host 和 Worker。直接运行目标目录中的旧产物不获得全构建身份保证。
用测试说明“哪些改动必须改变 identity，哪些故意不改变”。
只有当产品要求私有 payload 不兼容在启动阶段就被拒绝时，再讨论把相应规范化 schema 纳入同一个合同身份。
这属于现行 admission 决策的演进，不能悄悄引入第二套 fingerprint 或恢复被否决的 receipt 体系。

## 9. 先实验、再决定的性能问题

### 9.1 无源 I/O 的 projection 也可能昂贵

`project_retained` 的 adapter interface 没有 JobExecutionContext；runtime 限制其并发，但同步调用后才释放 permit、检查结果大小。
Host timeout 不等于中断运行中的同步计算。
[`adapter.rs`](../../crates/prisena-default-worker/src/adapter.rs)，
[`job.rs` L2205–2244](../../crates/prisena-format-worker-runtime/src/job.rs)

Parquet schema 的首次派生与 OnceLock 缓存也意味着 retained projection 并非永远 O(1)。
[`parquet_adapter.rs` L88–100、L180](../../crates/prisena-default-worker/src/parquet_adapter.rs)

建议先测接近已允许结构上限时的首次/后续 projection、并发四次 projection、期间取消其他 Job 的延迟。
若明显影响响应，再增加有界 ProjectionContext（cancel/deadline/work budget），或让可复用派生在适当生命周期计算。
保留“projection 不读源”的语义，不把这个语义误当作“无需调度和预算”。

### 9.2 Query runtime 的线程模型需要专门基准

`execute_query_job` 每次使用 `current_thread_runtime`；helper 使用 Tokio `new_current_thread`。
[`query_engine.rs` L159–177](../../crates/prisena-default-worker/src/query_engine.rs)，
[`plugin_support.rs` L35](../../crates/prisena-default-worker/src/plugin_support.rs)

这使提交到该 Tokio executor 的异步任务共用一个 executor thread；
`targetPartitions` 表达分区数，不能直接解释为使用相同数量的 CPU 核心。
但不能因此断言所有查询都单线程：I/O、blocking 工作或底层算子可能使用别的线程。

建议用 CPU-heavy aggregation / hash join，以及 I/O-heavy scan 比较受控的 1/2/4 executor threads，
同时测取消 p95、RSS、双 Window 公平性和物理计划指标一致性。
如果收益成立，再评估插件进程内共享且有界的 Query executor，避免每个 Job 自建大线程池。
本次没有跑性能基准，不给出加速倍数或提前宣称存在用户可见回归。

## 10. 可延后与不建议做的事

- **作者工具。** manifest schema/编辑器补全、只读 `plugin:doctor <id>` 可以汇总 feature、entry symbols、generated drift、
  wire、recordings 的问题；优先复用现有校验，不制造第二套 declaration authority。
- **通用 Document 词汇。** 当前 tone enum 含 RowGroup/ColumnChunk 等 Parquet 概念。
  等另一个实际 adapter 需要不同层级时，再讨论结构层级和语义 mark 的分离；不为假想格式放开任意 CSS。
- **全应用调度。** 当前有 per-plugin/per-Window 配额、每 Session 一个未完成 Query 的互斥，以及
  per-plugin execution permit；FIFO 和配额提供基本秩序，但尚不是 Window 间公平分享调度。
  多插件整体 CPU/RSS 竞争先量化；只有一个产品格式时，新增全局 scheduler 的收益尚不明确。
- **第三方插件、WASM、热卸载、独立版本、签名市场。** 都需要新的信任与产品决策，当前不应作为架构“完整性”的必做项。
- **按格式重新拆 Query/Run renderer、恢复插件私有 Workbench 状态、统一掉真实证据差异。** 会削弱当前设计已获得的 Locality。

每插件进程内一个无法 drain 的 Job 可能导致整个 epoch 被 fence，使同插件其他 Window 的 Session 失效；
这是共享进程的真实故障范围。保留已交付证据、明确失败原因和无自动 replay 的 Retry 比新增 per-tab 进程更符合当前范围。
[`job.rs` L3079](../../crates/prisena-format-worker-runtime/src/job.rs)，[启动与 epochs](../PLUGINS.md#start-hello-and-epochs)

## 11. 推荐实施顺序与证据标准

| 顺序 | 工作 | 产物与完成条件 | 相对成本 |
| --- | --- | --- | --- |
| 1 | 明确 BUILD_ID 范围；补资源统计 | 可验证的保证清单；Host/Document 字节账本与真实 baseline | 小到中 |
| 2 | 真实 Worker 本地 smoke + 复用 conformance driver | 正常与失败生命周期可重复运行；与人工 WKWebView 检查分清范围 | 中 |
| 3 | 结果所有权与释放 | 长期 Window 稳态；不破坏 Latest/Run/detach/Worker-loss 证据 | 中到高 |
| 4 | 结构化诊断 | 输入错误可解释，跨传输路径语义一致，有界且不泄漏凭据 | 中 |
| 5 | Worker 提供 Quick Look 导航；生成 bounds | 删除手写 hash/descriptor 和常量镜像，保留差分验证 | 中 |
| 可并行 | custom card error boundary | 相邻证据保留，局部 retry 不发起 native 工作 | 小到中 |
| 实验 | projection 与 Query executor 基准 | 用数据决定是否改 context/executor，不预设复杂方案 | 中 |

成本是工程相对判断，不是排期承诺。建议先补观测和真实运行验证，再动保留语义与调度。

## 12. 本次验证与历史结论的变化

本次实际执行：

```text
bun run format-plugins:check                         PASS，5 个生成输出一致
bun run plugin-imports:check                         PASS
bun test tests/format-plugins-generator.test.ts \
  tests/plugin-capabilities.test.ts \
  tests/format-operation-api.test.ts \
  tests/plugin-retention.test.ts \
  tests/inspection-document.test.tsx                 78 PASS，0 FAIL，932 assertions
```

这些结果证明本次所查声明、前端契约和 mock/recorded-data 测试通过。
未运行完整 Rust gates、真实 Worker native smoke、WKWebView visual smoke 或性能基准；
没有应用实现改动，不产生新的原生验收结论。

与 [2026-09-26 的研究](plugin-architecture-mature-projects-20260926.md) 相比，
“最小插件仍要实现大面积前端接口”“只支持 Parquet 的完整插件入口”“旧多重 fingerprint 与 package receipts”
已不是当前问题，不能照搬其代码定位与改进计划。
资源观测也已部分落实，当前需要补的是 Host delivered ownership 与 Document 覆盖。
本报告以 ADR-0155 后的实际代码为准，保留历史研究原文，不将建议当成实现事实。
