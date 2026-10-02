# Claude 插件分析的作者路径核查，2026-10-02

本文核查一份未完成的 Claude 分析工作流，范围是作者接入路径、声明重复和叶子模块耦合；不是该工作流已经通过 proposal/critic 的最终结论，也不是实现决策。

原始结果来源：`<Claude temporary task directory>/6489ca4e-2457-45ad-8053-06a346480045/tasks/wqp60heyk.output`。读取其结构化 `result.readers[0]`、`result.readers[6]` 和 `result.external`；未读取原始 `logs` 或 thinking。父级核查确认 7 个 reader、3 个 external 完成，proposal 与 critic 未完成。下文只引用必要的结果要点，再独立检查当前源码；不复制原始对话。

## 核查结果

### 1. 声明到 handler 的最后一段缺少结构性绑定：成立

`csv.schema` 分别出现在 manifest、Function 声明、operation 声明、`project_retained` 分派和 Document 引用中。`production_operation` 接受彼此独立的 `operation_key` 与 `function_id` 字符串；`assemble_worker` 根据 operation declarations 建路由，但路由指向 adapter 整体，adapter 再自行匹配 operation key。[声明 helper](../../crates/prisena-default-worker/src/plugin_support.rs)、[组装](../../crates/prisena-default-worker/src/adapter.rs)、[CSV 实现](../../crates/prisena-default-worker/src/csv_adapter.rs)、[CSV manifest](../../plugins/formats/csv/plugin.json)

`catalog.rs` 的 `UncallableFunction` 检查证明每个 Function 有 operation declaration，不能证明 adapter 的 `execute()` 或 `project_retained()` 实现了它。CSV 未匹配的路径会返回 `unsupported`。因此 Claude 提出的区别是准确的：**catalog 完整不等于 handler 覆盖完整**。[catalog 校验](../../crates/prisena-default-worker/src/catalog.rs)

判断：值得优先做小范围改进。先将 operation key、Function id、依赖和 handler 放在同一份 typed registration 中，或为声明的每种 operation 配有效测试请求验证 dispatch。不要用“给所有操作发空请求且不能返回 unsupported”代替协议测试：请求类型、Session 和授权前提不同。精确的“6–14 次”只描述被采样的两个 Function，不宜推广为全部插件的平均成本；即使消除部分字符串重复，也不自动解决跨 Rust/TypeScript 的域引用。

### 2. `capabilities` 与 `functions` 重复表达：成立，但不必立刻改 schema

`validateCapabilityRules` 双向校验 `open/recognize`、`preview`、`query`、`generate` 与能力的关系；其他 Function 一律归属 `metadataPreview`，而 `metadataPreview` 必须至少拥有一个此类 Function。在**当前这套语法规则下**，能力集合可由 Function 集合推导。[验证规则](../../scripts/format-plugins.ts)

判断：可由 generator 推导输出的 capability facts，减少 manifest 作者同时维护两份列表。另一种低成本选择是保留 capability 列表作为易读意图声明，并继续严格校验。两者都合理；不能仅因可推导就断言冗余字段必须删除。若删除，需要明确声明 schema 的演进方式并同步文档，不能悄悄改变 v3 authoring contract。

### 3. “只改一行共享代码”需要区分最小接入与完整验收：部分成立

最小 Open-only 接入仍成立：manifest、adapter、build config，加 Worker Cargo feature 一行，运行生成器；复用现有 icon 与文案不需要新的前端模块。这与已记录的 disposable CSV probe 一致。[新增格式指南](../PLUGINS.md#how-to-add-a-format)、[P3 记录](../SIMPLIFICATION_PLAN.md#phases)

完整接入还有真实的集中清单：

- `tests/wire-validators.test.ts` 虽然动态遍历 recordings，仍硬断言目录列表必须等于 `csv`、`parquet`；加入第三个 recording 后会失败。[测试](../../tests/wire-validators.test.ts)
- 图标验证只遍历手列的 Parquet、CSV recordings；新增 recording 不会自动进入该项检查。[图标测试](../../tests/document-icons.test.tsx)
- `record_browser_mock_payloads` 的 feature gate 和录制调用手列了两个插件。指南已经提示加入录制调用，但并非从 manifest 自动枚举测试驱动。[录制入口](../../crates/prisena-default-worker/src/host_query_tests.rs)
- `LEVEL_BY_ICON` 手列 `parquet` 和 `csvFile` 的 file level；新 target icon 若缺项仍能显示，只是不能由该表得到相应语义 tone。这是表现力接入，不是插件准入失败。[图标 level 表](../../src/components/document/documentIcons.ts)

需要纠正 Claude 的一处过度推断：bundle gate **已经提供** `PRISENA_EXTENSION_PROBE_CONFIG` 插槽，接受额外插件选择；不能说每个新插件都必须修改它的固定 profile 列表。[选择检查的扩展入口](../../scripts/check-selected-frontend-bundle.ts)

判断：优先从 manifest/recording index 派生测试清单，并把“最小插件可启动”与“正式加入所有验收和视觉词汇”分别写清。产品文档列出当前两个插件本身合理，更新这些说明不等于架构耦合；真正需要消除的是运行代码和 gate 中重复的身份枚举。

### 4. 可复用源访问能力仍挂在 Parquet feature 下：成立，提取范围应窄

`remote_store.rs` 的职责是 S3 transport bootstrap，`build_store` 接受远端授权、凭证及预算，不依赖 Parquet 类型；但模块及 `object_store`、`reqwest`、`http` 等依赖仅由 `plugin-parquet` 编译。`parquet_source.rs` 中也混有可复用的 remote revision/read budget 逻辑和真实的 `WorkerParquetReader`。[transport](../../crates/prisena-default-worker/src/remote_store.rs)、[source 模块](../../crates/prisena-default-worker/src/parquet_source.rs)、[feature 绑定](../../crates/prisena-default-worker/Cargo.toml)、[模块声明](../../crates/prisena-default-worker/src/lib.rs)

判断：这是第二个远端格式接入时的具体阻力，适合届时抽出小的 Worker 内共享 transport/source support。不要把约 1,090 行两个文件全当成通用层；其中 Parquet reader 的格式职责必须留下。也不能据此称当前 CSV 不支持远端是缺陷：其 declaration 只要求 `LocalFileRead`，产品没有承诺 CSV 远端读取。现有 runtime 允许其他 adapter 实现 `RemoteRead`，所以“只有 Parquet 才能实现远端”应改成“目前可复用实现的编译归属仍是 Parquet”。

### 5. Session release 的重复成立；统一所有 Revision 逻辑需保留格式边界

CSV 与 Parquet 的 `release_session`、`release_owner` 使用相同的 Session map 删除和 `SessionAdmission::release` 模式，可提炼一个小 helper。与此同时，CSV 的 `FileStamp` 校验和 Parquet 的 subject/read purpose/remote binding 不等价。[CSV release 与 revision guard](../../crates/prisena-default-worker/src/csv_adapter.rs)、[Parquet release 与 prepare_reader](../../crates/prisena-default-worker/src/parquet_adapter.rs)

判断：先统一重复释放及 owner 检查，保持 adapter 对 source revision 与格式证据负责。Claude 的“22–25% 样板可整体抽走”是人工分类后的估算，本次未证明这些行都能安全进入同一 `LocalFileSession` 抽象，也未通过第三个 adapter 实验验证收益。不能把这个比例当成重构可节省量。

### 6. 叶子模块的边界有两类耦合：都可核实，意义不同

`CsvOpenBudget`、`ParquetOpenBudget` 放在共享 `prisena-model::OpenBudgetPolicy` 中，叶子 reader 也直接使用这些类型。因此按 CSV 模板继续把新格式预算塞进同一 policy，会扩大共享模型的格式枚举。[共享预算](../../crates/prisena-model/src/open_budget.rs)、[CSV 叶子 reader](../../crates/prisena-csv/src/lib.rs)、[Parquet 叶子 reader](../../crates/prisena-parquet/src/lib.rs)

判断：保留 runtime 的通用 Session/Job 上限，让真正格式私有的 capture budget 归属 leaf/adapter，是值得探索的方向。但当前接口并不强制新格式必须在 `OpenBudgetPolicy` 添加字段；Claude 所说的隐藏共享编辑是“照搬 CSV 当前模板时会发生”，不是新增插件的必经条件。

本次另发现 `prisena-parquet` 的正常 dependency 是整个 `datafusion`，生产代码主要借它的 `arrow`、`parquet` re-export；示例中的烟测才使用 `SessionContext`。CSV leaf 已直接依赖 Arrow crates。[Parquet manifest](../../crates/prisena-parquet/Cargo.toml)、[Parquet imports](../../crates/prisena-parquet/src/inspection.rs)、[CSV manifest](../../crates/prisena-csv/Cargo.toml)

判断：将 Parquet leaf 改为直接依赖当前锁定的 Arrow/Parquet，并将示例 Query 的 DataFusion 需求留在 dev dependency，可让“可复用 reader”在依赖图上更清晰。当前规则只要求 leaf **shell-free**，不是 **engine-free**，因此这不违反现有合同。整个应用仍要 DataFusion，也不能预先承诺应用冷编译显著加速；需要单独测量 leaf-only 构建成本，并遵守依赖 pin 政策。

### 7. 默认 Rust 检查的覆盖边界值得写明：成立

Worker 默认 feature 是 `lifecycle-test-adapter`；实际插件 adapter 由 `plugin-*` 编译。仅运行默认 `cargo test --workspace --locked` 不代表 Worker 的 Parquet/CSV adapter 路径已测试。`default-worker:check` 另跑插件组合，指南也给了显式 feature 命令。[默认 features](../../crates/prisena-default-worker/Cargo.toml)、[组合检查](../../scripts/check-default-worker.sh)、[插件检查说明](../PLUGINS.md#checks)

判断：应把最小验证命令按改动文件映射到对应 features，减少作者误判。不能将此扩展成“workspace test 没测试任何 Parquet/CSV 代码”：workspace 的 leaf 单元测试仍然会运行。声明 bounds 在 TS generator 和 Rust constants 中双写也确实存在，适合加同源生成或针对边界的对照测试。[TS bounds](../../scripts/format-plugins.ts)、[Rust bounds](../../crates/prisena-format-plugin-contract/src/lib.rs)

## Claude external 结果的来源与使用边界

原结果保存了 3 个已完成的 external 对照：Zed/Lapce、Tauri 2、Grafana，每项附 `sources`、`lessons` 与不适用范围。与本次作者路径相关的来源索引包括：

- [Zed developing extensions](https://zed.dev/docs/extensions/developing-extensions)：manifest 与代码入口的作者路径。
- [Tauri build-time plugin Builder](https://docs.rs/tauri-plugin/latest/tauri_plugin/struct.Builder.html) 与 [Writing plugin permissions](https://v2.tauri.app/learn/security/writing-plugin-permissions/)：从声明生成作者可读 schema/reference 的思路。
- [Grafana backend SDK](https://grafana.com/developers/plugin-tools/key-concepts/backend-plugins/grafana-plugin-sdk-for-go) 与 [plugin protocol](https://grafana.com/developers/plugin-tools/key-concepts/backend-plugins/plugin-protocol)：作者接口隐藏传输实现的分层。

以上 URL 在原结构化结果中标为已获取；本次只核查其来源记录，未重新浏览，因此没有把其整段外部叙述当作独立验证事实。对 Prisena 的实质判断由上面的本地源码支撑。Wasm、独立发行版本协商、插件商店、动态 UI 隔离都不能仅凭这些外部参照就纳入当前任务。

本轮没有修改实现或运行新增格式实验。最值得继续验证的是 operation 与 handler 绑定、测试清单自动发现，以及第二个真正需要远端能力的 adapter 接入成本。那些仍依赖估算或未来需求的抽象建议，应保持为候选，而不是直接接受 reader 给出的 severity。
