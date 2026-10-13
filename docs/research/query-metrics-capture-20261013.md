# Query metrics：完整性与可关闭开销边界，2026-10-13

研究票：[核实 DataFusion 55.1.0 的完整 metrics 与可关闭开销边界](https://github.com/prisena/prisena/issues/650)。这是查询重设计的决策输入，**没有实现产品改动，没有运行性能实验**。研究只覆盖本次查询的引擎 metrics，不包含系统 profiling。

## 结论

1. 完整捕获可以定义为：在确定的终态边界，将本次执行实际暴露的每个 operator、partition 和 observation 连同全部 labels、原生类型与精确值冻结；不能把缺失指标补零，也不能先按名字聚合。这个承诺需要明确实际执行图、终态屏障和引擎未暴露的信息。
2. DataFusion 的 `MetricsSet` 是 `Arc<Metric>` 列表的浅快照，不是不可变数值快照；`metrics()` 没有分页 API，也没有通用的“所有生产者已经停止”屏障。去掉 `.take(64)` 不会自动满足完整性。[指标容器][df-metrics]、[数值类型][df-values]、[执行计划接口][df-plan]
3. 未找到覆盖全部 Query 算子的通用 instrumentation 开关。EXPLAIN 的 level/category 设置过滤显示；关闭 Prisena 的详细采集能跳过遍历、取值、带指标的格式化、投影、编码与保留，但不能声称没有引擎计数或计时开销。[EXPLAIN 设置][df-config]、[BaselineMetrics][df-baseline]
4. 现有 Query 的 plans/metrics 与 Results 共用一个 frame，完整 metrics 不能继续依赖该有限 header 作为唯一存储。无总指标截断与分块传输、分页展示兼容；存储/失败策略应由后续设计票决定。[当前 frame][p-frame]、[当前编码][p-encoding]

以上第 1、4 条是基于源码事实的设计建议，不是已实现行为。已确认的产品方向是：结果、计划、性能分析同等重要；在同一工作面反复查询；详细 metrics 默认开启、可关闭；关闭仍有结果和不带运行指标的计划；开启完整保留引擎实际暴露的 observation，显示可分页。

## 版本与证据方法

Prisena 基线为 [`264ff5097bcfd6a51536fba7e859582503a7a51f`][p-base]；[根锁文件][p-lock]固定 DataFusion 55.1.0 和 Arrow/Parquet 59.3.0。只读检查本机 Cargo registry 的这些精确版本，再用 GitHub API 核对第一方 tag：

- Apache DataFusion `55.1.0` → `7d3835c71f30cbd3c3ae4041732267f1f453097a`。
- Apache Arrow Rust `59.3.0` → `f90e061326bd821a7af09281d9e92de6f3b603d9`。

本文上游链接固定到以上 commit。引用的 18 个 DataFusion 文件（metrics 的 mod/value/custom/baseline/builder，execution_plan/coalesce_partitions/limit/recursive_query/display/analyze，config/format/common-runtime，Parquet metrics/opener/push_decoder，以及 memory_pool）和 Arrow reader metrics 文件，均通过本地内容的 Git blob SHA 与对应上游 Git object 比对，全部相同。没有依赖随 latest 漂移的 API 文档，也没有升级或修改依赖。

## 已核实事实

### 1. 什么是一个原始 observation

`Metric` 包含 `MetricValue`、有序 `Vec<Label>`、`Option<usize>` partition、`MetricType` 和可选 `MetricCategory`。partition 为 None 表示这个 operator 的所有分区；Some 是该 operator 的输出分区编号。`MetricType` 为 Summary/Dev；category 为 Rows/Bytes/Timing/Uncategorized，未声明的 None 与显式 Uncategorized 应原样区分。category 是语义分类，不是足以推导精确单位的通用单位系统。[Metric 字段与 getters][df-metrics]、[分类定义][df-format]

`MetricsSet` 是 `Vec<Arc<Metric>>`，插入不检查重名或重复标签；遍历全部原始项才能保留 observation。`aggregate_by_name()` 会把同名项并入一个值、清掉 partition，并通过新建 Metric 丢掉原 labels；`timestamps_removed` 和 level/category/name filters 也会删项。不能用这些展示 helper 制作完整原始快照。[容器与聚合][df-metrics]

| `MetricValue` | 能精确保留的原生值 | 必须保留的语义 |
| --- | --- | --- |
| OutputRows、SpillCount、SpilledBytes、OutputBytes、OutputBatches、SpilledRows、Count | `Count::value()` 的 usize 整数 | 保留 variant 和原名；自定义 Count 的物理单位不能只凭 variant 猜测 |
| CurrentMemoryUsage、PeakMemoryUsage、Gauge | `Gauge::value()` 的 usize 整数 | 前两者为 bytes；任意 Gauge 不保证是 bytes，且是观察时的读数，不是时间序列 |
| ElapsedCompute、Time | `Time::value()` 的纳秒整数 | `elapsed_compute` 是被计时的计算片段墙钟时间，不是 OS CPU time，也不是 Query 总耗时；可含线程未获调度的时间 |
| StartTimestamp、EndTimestamp | `Timestamp::value()` 的 `Option<DateTime<Utc>>` | 保留 None 与真实时间，保留亚秒精度；不可把缺失时间写成零或 Query 时间 |
| PruningMetrics | pruned、matched、fully_matched 三个整数 | 不只保存展示出来的 total/箭头文案，完整保留三项 |
| Ratio | part、total、merge_strategy、display_raw_values | 保留分子分母和引擎合并策略；不能只留四舍五入百分比 |
| Custom | 原名、原生 Display；需要类型专用 adapter 才能保留内部结构 | 通用 trait 没有结构化 serialize/freeze；`as_usize()` 默认甚至可以是 0，不能当作通用真值 |

上述 variant、getter、精度和时间语义见 [MetricValue / Count / Gauge / Time / Timestamp / Pruning / Ratio][df-values]；Custom 的接口边界见 [CustomMetricValue][df-custom]。数字跨 WebView 时如何编码是后续 wire 决策；若用 JS Number，usize 的 64 位范围不能全部精确保留，建议原始整数使用十进制字符串或等价无损编码。

Raw Display 不是无损数据库：Count 使用 human-readable 缩写，Time 使用可读单位，Ratio 的百分比会舍入且允许不显示原数；Pruning 显示派生 total，并可能隐藏零 fully_matched。原始类型值和原生显示可一起保留，不能从 Raw 逆向解析出精确值。[值与 Display][df-values]

当前 Prisena 保留 name/value/unit/scope/partition/labels，但不保留上游 variant、MetricType、MetricCategory；Ratio 仅保留 part/total 字符串，Pruning/Custom 走 Display。要兑现上述完整性，除取消数量/字节裁剪，还需更新冻结模型。[当前 RunMetric][p-runmetric]、[当前取值函数][p-value]

### 2. “快照”与终态边界

`ExecutionPlanMetricsSet` 内部是 `Arc<Mutex<MetricsSet>>`；register 和 clone_inner 短暂持有容器锁。clone_inner 复制整个 observation 的 Arc 列表，原值没有深拷贝。Count/Gauge/Time 和 Pruning/Ratio 使用共享原子值；Timestamp 使用自己的 mutex；多个分量/多个 metric 的读取也不是一个事务。仅 clone 一次、以后分页读这些 Arc，会得到继续变化的值。[容器锁][df-metrics]、[值存储][df-values]

`ExecutionPlan::metrics` 的文档要求在各分区执行后观察完整集合，并明确值可继续变化；而 Parquet 的部分 counters 会在运行过程中遇到非零读数时才注册，因此不能用执行前的列表当作最终全集。`BaselineMetrics` 的 end_time 还可能在 Drop 时落定。[执行接口][df-plan]、[Parquet 延迟注册][df-parquet-metrics]、[Baseline 完成与 Drop][df-baseline]

根输出流 EOF 是结果完成的证据，但不是任意子任务都已停止的通用证明。LIMIT 可因满足行数而丢弃输入；`SpawnedTask` Drop 发起 abort，而不是 join；已经开始的 blocking task 不能借这个 abort 强制停止。失败/取消更不能声称“完成了原本未执行的工作”。由此推论，完整终态快照需要证明：本次实际开始的生产者与其清理已经静止、延迟注册已结束，再取得新列表并冻结值；未达到该条件时只能明确标记观察边界/不完整。[LIMIT 输入释放][df-limit]、[SpawnedTask][df-tasks]、[Baseline][df-baseline]

现有 Prisena 在 root stream drain 后提取 metrics，之后丢弃 table/provider 并同步 drop Query runtime；其“采集”与“runtime drain”不是同一个步骤。当前 stream 错误、取消不发布 Run；本研究没有验证任意 operator 在现有采集点都已静止，也不建议仅把既有点改名为全局 terminal barrier。[当前执行与采集][p-execute]、[当前 runtime 生命周期][p-job]

### 3. “确切执行图”必须包含哪些对象

必须沿本次执行的对象读取，不能重建等价计划来索要 metrics。还存在两个明确边界：

- `execute_stream(plan, context)` 在多分区 root 情况下内部新建 `CoalescePartitionsExec`，只返回流；外部持有的原 plan 不包含这个 wrapper。因此只遍历传入的 root Arc，并不自动包含实际执行 wrapper 的 metrics。[execute_stream][df-plan]、[CoalescePartitionsExec][df-coalesce]
- `RecursiveQueryExec` 的 children 是静态/递归模板，运行时迭代会 reset/rebuild recursive term 再执行。只遍历模板不能通用地覆盖每个动态实例。Prisena 当前显式关闭 recursive CTE，因此这条是通用完整性边界，不是要求扩大产品范围。[递归执行][df-recursive]、[当前配置][p-context]

共享子计划可能通过多个父边指向同一 Arc；遍历边的树形展示和去重后的 operator 实例是两件事。建议实例仅冻结一次、所有父边保留，不把一个共享 observation 多计几次；pointer 只可用于本次 native 遍历去重，不能成为持久/跨 Run 身份。`children()` 返回 Arc 引用、metric 本身也可共享，公共接口没有全局 operator/observation ID 或动态实例历史。[执行接口][df-plan]、[指标容器][df-metrics]

### 4. 关闭详细采集能省什么

源码边界可拆为三层：

| 工作 | 默认开启/手动关闭的可选产品采集可以控制什么 | 已核实边界 |
| --- | --- | --- |
| 引擎内部 instrumentation | 不能以单一公共开关承诺全关 | BaselineMetrics 构造时即注册、记录 start；counter/timer 由算子更新；没有找到覆盖全部算子的 session/config gate |
| Prisena snapshot / evidence | 可不遍历 metrics、不取值、不构造带指标 Raw/Profile、不编码和持有 metrics；计划仍可保留 | 当前这些步骤集中在执行后 `physical_artifact(..., true, ...)` 与 projection/capture 路径，可与无运行指标计划区分 |
| 执行与资源治理 | 不应因产品 metrics 关闭而跳过 | MemoryPool 的 reserve/try_grow/release、spill 决策、取消/drain 和权限/源修订检查属于执行正确性 |

第一层的结论来自 public metrics builder、Baseline、SessionConfig/ConfigOptions 与 explain display 路径的核对，属于**在此版本已审计入口中未发现通用开关**，不是对每一个自定义 operator 的不存在性证明。`datafusion.explain.analyze_level` / `analyze_categories` 控制 EXPLAIN ANALYZE 的输出选择；它们不是 instrumentation disable。[配置][df-config]、[Analyze rendering][df-analyze]、[Baseline][df-baseline]、[当前采集][p-execute]

Parquet 59.3.0 的底层 `ArrowReaderMetrics` 确实有 Disabled/Enabled，只覆盖 predicate-cache 内/外读取记录计数；DataFusion 55.1.0 Parquet opener 显式创建 Enabled，随后复制到 file metrics。这个局部能力不能当作整个 Query 的开关；如要控制它，需要另行评估 provider/upstream 接口，不在本研究中改依赖。[Arrow reader metrics][arrow-metrics]、[DataFusion opener][df-parquet-opener]、[复制路径][df-parquet-push]

当前 Prisena 的 QueryMemoryPool 把本地池与 Worker ledger 组合，拒绝超额、回滚、归还 reservation；这是强制的资源治理，不是 `plan.metrics()` 的可选展示读数。引擎 reservation 也不等于进程 RSS。现有 Worker diagnostics 另有开关、边界计时与有界 spill summary，不能把该开关或其 65,536 metrics 扫描界限并入产品“完整 metrics”承诺；用户已明确系统 profiling 不属于本次范围。[MemoryPool 接口][df-memory]、[Prisena 资源池][p-memory]、[独立诊断与 spill 采样][p-diagnostics]

### 5. 无总数裁剪能否流式导出

可以按 operator / observation 逐项冻结并写入分块存储，展示按需读窗口；这不要求把全体 metrics 同时塞给 WebView。但是公共 `metrics()` 返回完整 `MetricsSet`，常见实现 `clone_inner()` 需要在锁内 clone 当前 operator 全部 Arc 条目；没有 offset/limit cursor。至少存在“引擎原本保留的全集 + 当前 operator 的引用列表”的内存成本。不能承诺 O(一条 metric) 的全链路峰值，也不能通过分页展示消除引擎原生存储。[容器实现][df-metrics]

容器锁不必覆盖后续编码和 I/O；各原子值、Timestamp 锁及 Custom Display/getters 的成本仍存在。完整冻结应先处理静止性；在运行中逐块读取不等于同一时刻的全局快照。Custom 没有通用可序列化快照，遇到未支持类型只能明确保留可见原生表示/报告结构化能力边界，不能声称其内部状态无损。[值实现][df-values]、[Custom][df-custom]

现有 Prisena 的每-node 64 metrics、16 labels、字段字节截断、graph 2,048 nodes、Raw 1 MiB 均可让证据缺失；schema 和前端也执行这些界限。另有 16 MiB header、默认 8 MiB 总 frame（可配 1–64 MiB）。header 先占用空间，再裁 Results；header 太大会让已执行查询在编码阶段失败。Raw 当前先 `with_full_metrics(...).to_string()` 再裁字符串，也并非分配上限。[当前上限与模型][p-model]、[当前捕获][p-execute]、[当前格式化][p-raw]、[frame][p-frame]、[编码][p-encoding]、[Job 设置][p-policy]

## 设计建议与尚待 HITL 决定

以下是推论/建议，不能当成已经通过的架构决策：

- 使用冻结的原始 observation 集合为事实源；保留 operator 实例/父边、partition、同名项序号、完整有序 labels、variant、name、type/category、精确 typed value。搜索、排名和聚合另做派生视图，并明确聚合语义。
- “关闭”定义为不生成/保留详细运行 metrics；继续保留结果、无运行指标计划和执行正确性所需治理。对外说明不承诺引擎 instrumentation 零开销，不臆造节省百分比。
- 先定义实际执行 root 的收集边界与成功/失败/取消的静止屏障，再定义无总裁剪导出；不得为了拿 metrics 重跑 SQL。冻结不能长时间持有会保留 Query reservation 的 plan/context/provider，仅保留 metric Arc 也不能替代完整列表与终态证明。
- metrics 的完整存储与有限传输分开；产品完整性不使用“超过 N 条即静默截断”。资源耗尽、写盘/传输错误、取消如何表示，以及是否仍保留成功 Results，由后续票决定。没有无限内存或磁盘承诺。
- 后续实现需证明的最小反例：超过 64 个 observation 和 16 个 labels；重复名称/labels；大整数；Pruning 的 fully_matched；Ratio 的 merge 策略；多分区 root wrapper；LIMIT/取消后 end_time；采集关闭仍保留计划/结果；大 evidence 不挤掉 Results。这里列验证对象，没有编写测试或运行性能基准。

后续 HITL 仍需决定：独立采集的完成/失败/取消状态、完整快照的存储与跨 Worker/窗口寿命、原始 evidence 与计划视图的关联、Custom 能力边界的展示方式。研究票可据此关闭；这些产品选择不由 AFK 研究代答。

## 验证记录

完成：精确版本源码阅读、19 个上游文件内容一致性检查、GitHub immutable ref 校验、文档相对链接及 `git diff --check`。未运行：产品构建、native smoke、性能/内存基准。文档不宣称新的实现或 native acceptance。

[p-base]: https://github.com/prisena/prisena/tree/264ff5097bcfd6a51536fba7e859582503a7a51f
[p-lock]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/Cargo.lock
[p-model]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-model/src/query_result.rs#L48-L81
[p-runmetric]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-model/src/query_result.rs#L455-L483
[p-value]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-query/src/lib.rs#L1107-L1224
[p-execute]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-query/src/lib.rs#L462-L660
[p-raw]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-query/src/lib.rs#L686-L708
[p-job]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-default-worker/src/query_engine.rs#L237-L287
[p-context]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-default-worker/src/query_engine.rs#L755-L802
[p-encoding]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-default-worker/src/query_engine.rs#L615-L677
[p-frame]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-plugin-sdk/src/tabular_frame.rs#L21-L60
[p-policy]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-format-plugin-contract/src/job_policy.rs#L510-L537
[p-memory]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-default-worker/src/query_memory.rs#L57-L132
[p-diagnostics]: https://github.com/prisena/prisena/blob/264ff5097bcfd6a51536fba7e859582503a7a51f/crates/prisena-query/src/lib.rs#L156-L205
[df-metrics]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-expr-common/src/metrics/mod.rs
[df-values]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-expr-common/src/metrics/value.rs
[df-custom]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-expr-common/src/metrics/custom.rs#L90-L114
[df-baseline]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-expr-common/src/metrics/baseline.rs
[df-format]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/common/src/format.rs#L214-L336
[df-plan]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-plan/src/execution_plan.rs
[df-coalesce]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-plan/src/coalesce_partitions.rs
[df-recursive]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-plan/src/recursive_query.rs
[df-limit]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-plan/src/limit.rs#L650-L699
[df-tasks]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/common-runtime/src/common.rs
[df-config]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/common/src/config.rs#L1770-L1820
[df-analyze]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/physical-plan/src/analyze.rs#L474-L520
[df-parquet-metrics]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/datasource-parquet/src/metrics.rs#L106-L278
[df-parquet-opener]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/datasource-parquet/src/opener/mod.rs#L1424
[df-parquet-push]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/datasource-parquet/src/push_decoder.rs#L476-L485
[df-memory]: https://github.com/apache/datafusion/blob/7d3835c71f30cbd3c3ae4041732267f1f453097a/datafusion/execution/src/memory_pool/mod.rs
[arrow-metrics]: https://github.com/apache/arrow-rs/blob/f90e061326bd821a7af09281d9e92de6f3b603d9/parquet/src/arrow/arrow_reader/metrics.rs#L23-L113
