# 插件运行时实验：线程、投影、观察延迟与构建口味

本报告是 Phase 4 的实际测量，不是生产 runtime 改动或新的 native acceptance。
源码基线为 `d1c2a5b47b6dfe81796a1e37834c870c051c403d`（Phase 1，PR #555）。
测量于 2026-10-02 15:57 UTC 开始；机器报告 Darwin 27.0.0、arm64、12 个逻辑 CPU，
Rust 1.98.1、DataFusion 55.1.0。使用未优化的 Cargo test profile；未测 RSS，未清理 OS page cache，
没有控制机器上其他进程的负载。不能把这些数字外推为 release app 的性能承诺。

全部原始样本、机器信息、基线与实验源码摘要见
[JSON 记录](plugin-runtime-probes-20261002.json)。小规模校验结果没有混入正式样本。

## 结论

1. **Query 的线程模型值得进入下一轮生产设计验证。** 固定数据和相同物理计划后，
   多线程 Tokio executor 对 CPU 聚合和 hash join 有明显收益；这不再只是源码推测。
   本次不更改生产默认值，也没有验证共享 runtime 的 Job drain/资源隔离。
2. **这两个 fixture 的 retained projection 没有表现出严重冷启动问题。** 宽文件的
   首轮投影比热投影多约 3.47 ms，四个同时请求仍正常完成。更大的允许范围尚未覆盖，
   所以结果不能证明任何投影都便宜，或不需要计算/取消契约。
3. **150 ms 的 native watch 确实形成可见的观察延迟。** 这里测到的是受控 Job 从
   adapter 返回到 recording Channel 看到 `completed`，包含终态整理和 RPC，而不是 WebView 绘制时间。
4. **默认与 test-controls 构建的行为差异不在当前契约身份中。** 四个交叉目录组合均通过
   实际的进程内 control/bulk lane 准入，同一 SQL 的结果随执行端编译口味变化。
   这支持进一步讨论声明 build behavior profile；不支持恢复 receipts、插件包或独立版本体系。

## 实验接口与复跑

工具只增加 ignored unit tests 和协调脚本，没有新 integration target、依赖或产品插件。
所有 Cargo 调用明确使用 `--lib`，不构建、复制或替换实际 Host/Worker 可执行文件。
默认 target 是单独的 `target/runtime-probes`；不要把不同 checkout 指向同一个 Cargo target。
新 checkout 的 Tauri 单测需要生成的图标，脚本在缺失时运行已有的 `bun run icon`。

```sh
python3 scripts/probe-plugin-runtime.py \
  --output /tmp/prisena-runtime-probes.json

# 先验证工具；小规模结果应与正式结果分开保存
python3 scripts/probe-plugin-runtime.py --quick \
  --output /tmp/prisena-runtime-probes-quick.json

# 可独立复跑一个方向
python3 scripts/probe-plugin-runtime.py --stages watch flavor \
  --output /tmp/prisena-runtime-transport.json
```

本次在隔离 worktree 使用其自己的 target。外部依赖缓存通过 APFS clone 复制，随后清理
副本内全部 14 个 workspace packages；没有硬链接或共享主 checkout 的产物。
脚本固定 `CARGO_BUILD_JOBS=2`、test opt-level 0，并关闭可选性能日志。

实验入口：

- [Query executor probe](../../crates/prisena-default-worker/src/query_runtime_probes.rs)
- [Projection / flavor probes](../../crates/prisena-default-worker/src/host_runtime_probes.rs)
- [JobEventHub 中的 ignored watch probe](../../src-tauri/src/job_events.rs)
- [协调脚本](../../scripts/probe-plugin-runtime.py)

## 1. Query executor

固定 262,144 行、四个输入分区、DataFusion `targetPartitions=4`、8,192 batch size、
512 MiB 引擎内存配置、关闭 spill，并使用当前默认的结果保留界限。
仅改变 Tokio executor：current-thread、2 个 worker threads、4 个 worker threads。
这些数字不是进程总线程数；multi-thread runtime 的调用线程和 blocking 工作也可能参与执行。

CPU 聚合与 hash join 使用四分区真实 Arrow/MemTable。聚合计算逐行 MD5、长度与分组 SUM；
join 的右侧筛选八分之一的 id，并执行真实 `HashJoinExec`。
scan 使用同一批数据写出的 9,088,979 B Parquet 文件，经 ListingTable 读取，OS cache 未清空。
每类 workload 先各配置预热一次，再运行五轮，轮换配置顺序。

计时包括 `execute_query_async` 的 SessionContext 创建、规划、完整执行/排空及证据收集；
不包括 fixture/TableProvider 创建、Tokio runtime 创建和最终传输 frame 编码。
因此 scan 数据不是插件 guarded reader、Host RPC 或完整 app 的端到端耗时。

每次样本必须满足独立计算的结果值；聚合的 256 个桶全部校验，join/scan 的总和全部校验。
同时验证四个计划阶段、执行阶段的 `SameExecutionInstance`、正确的终态 `output_rows`，
以及同 workload 在所有线程配置下的 planned physical text SHA-256 一致。
生产叶模块仍只构造、执行并读取同一个 physical-plan Arc，实验调用的是该现有路径；没有另造指标。
[Query 执行源码](../../crates/prisena-query/src/lib.rs)

单位为 ms，表格为中位数 `[最小值, 最大值]`，每格五个正式样本。

| Workload | current-thread | 2 worker threads | 4 worker threads |
| --- | ---: | ---: | ---: |
| CPU MD5 聚合 | 550.83 [543.01, 561.92] | 277.35 [275.88, 278.99] | 146.88 [146.09, 149.58] |
| 等值 hash join | 80.47 [79.05, 83.81] | 47.03 [45.68, 47.27] | 34.50 [33.74, 36.09] |
| Parquet warm-cache scan | 22.89 [22.22, 23.34] | 16.01 [15.16, 16.59] | 14.52 [13.23, 15.32] |

在这组 debug workload 中，4-thread 的中位数分别约为 current-thread 的 1/3.75、1/2.33、1/1.58。
收益不是统一常数。下一步应覆盖 release profile、真实 guarded Parquet provider、多 Window 竞争和
线程/RSS 成本和 Job permit/后台任务 drain，再选择生产 executor；不能仅凭一个 CPU workload 固定默认 4 threads。

### 取消返回与 runtime 销毁是两个时刻

每种配置另执行五次真实大 cross join。独立线程在 Query future 开始后等待 50 ms，
记录实际发信时刻，再通过与生产结构一致的 biased `select!` 使执行 future 被丢弃。
分别计量发信到 future 返回、发信到该 runtime 完成析构。
此测量可覆盖规划阶段，不是精确标定的“某算子开始后 50 ms”，也不包括取消 RPC、JobEventHub 或 UI。
被取消的尝试没有伪造成功结果或终态计划。

| Executor | 信号 → future drop | 信号 → runtime drop |
| --- | ---: | ---: |
| current-thread | 48.395 [48.092, 55.308] | 48.423 [48.136, 55.356] |
| 2 threads | 0.201 [0.143, 0.238] | 8.214 [7.235, 12.196] |
| 4 threads | 0.207 [0.127, 0.388] | 10.868 [9.492, 14.308] |

多线程情况下“取消 future 已返回”明显早于 runtime 完成析构。
后一个时刻只是这个独立 executor 收敛的测量代理，不是生产 Job 完整 drain 的证明：
本实验没有计量 guarded provider/source guard 的释放、Job permit 归还、Host 终态，
也没有在共享 runtime 中统计残留任务。当前每 Job 自有 runtime 的析构参与收敛；
如果未来改共享 runtime，必须另外证明子任务排空后才归还 Job permit/报告终态。
此次结果不能授权直接把 executor 换成一个无生命周期约束的全局 pool。

## 2. Retained projection

使用真实 Parquet adapter、Host Workbench 和进程内双 Unix stream gRPC。
计时从 Host 请求 `parquet.schema.v1` 到私有 JSON decode 完成；不包含 WebView/React。
每次首轮测量都先打开全新 Session；每个 fixture 五次冷样本、每次之后七次热样本。
再以三个新 Session 各发四个同时开始的首轮请求。所有返回均核对 Document page schema 与 `schema` id。

| Fixture | 实际 footer 形状 | Open 中位数 | 首轮投影 | 热投影 | 四并发首轮的每请求耗时 |
| --- | --- | ---: | ---: | ---: | ---: |
| tracked canonical，346,300 B | 6,000 行；12 Row Groups；15 leaf columns | 29.27 | 6.01 [5.88, 6.15] | 6.00 [5.80, 6.26] | 7.20 [6.84, 7.80] |
| 临时 wide，15,569,909 B | 32,768 行；1,024 Row Groups；32 leaf columns | 1,939.77 | 12.34 [12.19, 12.60] | 8.88 [8.48, 9.33] | 14.85 [14.20, 15.29] |

投影数据同为 ms，中位数加范围；热样本 n=35，并发每请求样本 n=12。
wide 是临时生成文件，未覆盖 canonical fixture；采样后删除临时文件。
它有 32,768 Column Chunks，仅为当前 262,144 声明上限的八分之一，不是最大结构压力测试。
[当前 Open bounds](../../crates/prisena-model/src/open_budget.rs)

wide 首轮与热投影中位差约 3.47 ms，不能把该差值完全归因于 OnceLock 的列存储折叠：
首次请求的分配、RPC 和其他 cache 也在计时内。
本轮中约 1.94 s 的 Open 比投影更昂贵；若针对这个 fixture 优化交互，应先分解 Open 的实际成本。
投影没有取消/deadline context 的结构事实仍成立，但本次没有复现投影阻塞全部容量的故障。

## 3. Native watch 的观察延迟

实际运行当前 JobEventHub、真实 Worker runtime 的 Job/结果状态机与私有 gRPC。
工作由已有 lifecycle adapter 执行，受控 hold 分别为 10/40/80/120/160/200/260 ms，每种三次。
记录 adapter 返回时的 `Instant` 和 recording Channel 解出 `completed` 时的 `Instant`。
差值包含 runtime finalization、150 ms watch 调度、PollJobs RPC、事件序列化/解析与 Channel 交付。
没有用两次理想时钟相减代替执行，也没有把它标成 spawned Worker 或 WKWebView 测量。

| 请求 hold（ms） | adapter 返回 → Channel completed 中位数（ms） |
| ---: | ---: |
| 10 | 142.75 |
| 40 | 113.35 |
| 80 | 73.07 |
| 120 | 32.98 |
| 160 | 146.89 |
| 200 | 105.70 |
| 260 | 45.17 |

21 个受控样本合计中位数 105.70 ms，范围 32.36–146.95 ms。
这是人为选择的完成相位，不能解释为用户总体的平均值或 p95。
相位变化出现预期的轮询阶梯；优化很快的 Job 的可见完成时间时，watch 层值得单独验证。
仍应先测更短周期或事件方案的控制 lane 流量、CPU 与多 Window 行为，不能仅据此要求重写协议。

## 4. Build flavor 交叉矩阵

分别编译 `plugin-parquet,query,generate`，以及加 `query-test-controls` 的库测试程序。
通过真实 `describe_worker()` 导出临时描述；另一构建将该描述的 operation catalog 用作 Host 的
WorkerConnection 配置，实际执行 control/bulk Hello、Open、同一条测试 SQL。

两种构建都报告：

- `BUILD_ID = 15c1cc453649130d`
- protocol `prisena-worker-protocol-v2`
- described plugin facts/catalog SHA-256 `abfe5d30fbb430091c9b5bf3d4c8be5b32322e7ba4ae46053a492d9fe672323f`

SQL 为 `/* prisena-test:fail */ SELECT 1 AS one`。默认构建校验真实返回值 1；控制构建校验 `queryInjectedFailure`。

| Host catalog 来源 | 执行 Worker 口味 | 进程内 lane 准入 | 实际 SQL 结果 |
| --- | --- | --- | --- |
| default | default | 接受 | 1 行，值 1 |
| default | test-controls | 接受 | `queryInjectedFailure` |
| test-controls | test-controls | 接受 | `queryInjectedFailure` |
| test-controls | default | 接受 | 1 行，值 1 |

此处没有启动实际 Worker binary，也没有执行启动流上的 JSON Hello。
根据其[相等检查源码](../../crates/prisena-format-plugin-host/src/supervision.rs)，上述相等字段没有额外
能力区分 `testControls`；这是源码推论，不是本次 spawned mixed-binary 验收。
正常[构建选择流程](../BUILD.md#selection)仍会配对构建产物，不能据此声称当前发布包正在混用。

建议先保留这张可复跑矩阵并准确表述 contract-source identity 的范围。
若发布要求生产 Host 必须拒绝开发控制 Worker，再做一个小而明确的 build behavior profile 准入决策，
并用真实 spawn 混配验证该决策；不把产品行为位藏进 Query 设置，也不恢复旧 package/receipt 架构。
本系列在这里完成可复跑的测量与下一步门槛，不改生产 executor 默认值或准入协议。

## 检查与未完成的验证范围

- 两个小规模校验方向及完整七记录实验运行成功；失败的工具调试运行没有进入 JSON 样本。
- Default Worker 与 Tauri lib/tests 的严格 Clippy 通过；生产执行代码未改。
- 验证工作记录：默认 `plugin-parquet,query,generate` 的 Worker lib suite **47 passed / 4 ignored**；
  `prisena --lib job_events::tests` **15 passed / 1 ignored**；现有
  `test_controls_hold_until_canceled_and_inject_a_failure` 在带 `query-test-controls` 的构建中 **1 passed**。
  Worker 两种 feature 集和 Tauri 的 `cargo clippy --lib --tests --locked -- -D warnings` 全部通过；
  `cargo fmt --all -- --check`、`git diff --check`、Python AST、研究链接及测量源码摘要一致性检查通过。
- 当前没有 release benchmark、spawned-process 混配、WKWebView latency、最大 allowed metadata 结构、
  真实多 Window Query 压力或 RSS 测量；任何后续生产改动仍需各自 native smoke 与契约检查。

这批产物回答的是“哪里存在可测量的成本或保证缺口”。性能收益、正确的生命周期和发布物准入
应分别用自己的验证闭环推进，不用一个吞吐数字替代其余两项。


## 2026-10-03 集成复核

历史性能样本与上面的 #555 基线保持原样。合并诊断、结果所有权、Document helpers 和
operation conformance 后，另做一次 `--quick` 全方向复跑，得到七条有效记录；
[集成 quick JSON](plugin-runtime-probes-integration-20261003.json) 与正式性能样本分开。
该临时 checkout 的 HEAD 为 `61197646`，并包含当时未提交的 conformance/实验补丁；
脚本所列七个源文件的摘要 `29c3e4e1dcaa4c6f1954502a8500f32716c2ba090c8b70fc544362eb91f86b6a`
与最终集成工作区相同。这个有限源码摘要不是整个 dirty checkout 的身份。

最终集成工作区的 locked workspace 测试 **532 passed / 1 ignored**，workspace strict Clippy、
完整 `default-worker:check`、rustfmt、Python AST 和相对链接检查通过。完整 development selection
为 **72 passed / 4 ignored**（三个实验入口及既有 recording 默认不跑）。这次 quick 复核确认工具
在新契约下能执行，不替代原性能实验，也不建立 release、spawned Worker 或 UI 验收。
