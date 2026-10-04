# 插件运行时测量：元数据表构造、Job 通道、状态锁与凭据串行，2026-10-04

本文是[插件平台后续计划](plugin-platform-followup-plan-20261004.md)第 2 阶段的测量记录，依据[复评](plugin-architecture-assessment-20261004.md) §7.2.4、§7.2.5 与 §7.3。
本阶段只新增默认 ignored 的进程内探针和探针脚本参数，生产行为不变。
它不是原生（WKWebView）验收，也不是 spawned Worker、release 包或真实 S3 的测量，不构成性能承诺。
[2026-10-02 探针记录](plugin-runtime-probes-20261002.md)是另一轮的历史基线，本文不改写它。

## 结论

数字均为中位数，格式为“优化构建 / 未优化构建”；构建档的定义见“环境与复跑”。

1. **默认 Open 预算能保留 500,000 个 Page，但保留不到 262,144 个 Column Chunk。**
   50 万 Page 的文件保留了 148.4 MB，500,001 个 Page 被 Page 上限拒绝。
   Column Chunk 先撞上 192 MiB 的单 subject 保留字节：本文的形状下 237,632 个可保留，247,344 个被拒，名义的 262,144 个也被拒。
2. **每次 scan 都构造整张表的全部列。** `COUNT(*)` 投影 0 列，`LIMIT` 单列投影 1 列，构造的却都是 15 列。
   在 Page 上限处，`pages` 每次构造 62 / 187 ms，产生 61.8 MiB Arrow 数组，约为该 Session 保留字节的 44%。
   在 237,632 个 Column Chunk 处，`column_chunks` 每次构造 63 / 230 ms，产生 52.8 MiB。
   这笔成本发生在物理规划里：Page 上限处的 `COUNT(*)` 整个 Job 67 / 199 ms，构造占 66 / 188 ms。
3. **实测构造次数：** 单表查询 1 次；自连接、引用两次的 CTE、`UNION ALL` 各 2 次；`information_schema` 查询 0 次。
   在 Page 上限处，自连接的 Job 为 152 / 687 ms，其中两次构造 130 / 393 ms。
4. **构造期间到达的取消，要等计划里所有构造完成才生效。** Cancel 的 Ack 在 0.1 / 0.26 ms 内返回。
   但 Page 上限处的自连接要 132 / 460 ms 才变为 Canceled，比第二次构造结束晚 3–4 / 23–25 ms。
5. **结果收尾在全局 state 锁内计算结果的 SHA-256（源码如此）；从外部观察，锁不可获得的时间随结果大小大致线性增长。**
   默认上限 8 MiB 的结果，观察到的最长不可获得区间约 23 / 234 ms；最大的 64 MiB 约 177 / 1,873 ms。
   运行时自报的收尾时长（含等锁）、同期每 200 µs 调用一次 channel 视图的最慢调用都与之相当，也与同尺寸 SHA-256 的耗时一致。
   这些是外部采样与间接观察，不是锁内的精确计时。无竞争时，为 1,024 个已报告 Job 调用一次 channel 视图只需 0.3–0.8 / 1.1–1.2 ms。
6. **Job 通道的 Ack 在压力下仍是毫秒级。** 8 个线程同时取消 512 个 Job 时，cancel 的 p99 为 2.0 / 7.1 ms。
   采样到的 Host 在途请求峰值在 submit 与 cancel 阶段随并发调用者数变化（1 与 8），但 8 个线程丢弃与释放结果时为 12 / 13。
   handle drop 没有专测，这些样本不证明在途请求有固定上界。16 个持续汇报进度的 Job 稳定在每秒 64 条快照，250 ms 的节流成立。
   并发的 2 MiB 结果收尾期间，submit 的 p99 为 12 / 413 ms。
7. **在默认设置下，准入先被结果池的字节数卡住，`unclaimedResults` 的 64 个计数不起作用。**
   Host 默认每个 Job 的结果上限是 8 MiB。实测默认池能接纳的 Job：
   - 声明 2 MiB 响应的操作 32 个；
   - 声明 64 MiB 的操作（与引擎 Query 同量级）8 个；
   - 池调到最大（1,024 个、1,024 MiB）时，上面两种分别为 512 和 128 个。
8. **JobEventHub 逐个等待凭据解析，期间同一连接的所有事件推送都停下。**
   一个远程 Job 的凭据解析要 D 时，同一连接上早已在 Worker 完成的本地 Job，其 completed 事件晚到约 D。
   两个远程 Job 同时等凭据时，它们占满默认的 2 个 Open slot：本地 Job 先排队约 D，完成事件再晚约 D。
   不同 Window 也共用这些 slot：另一 Window 的短 Job 在两个 1.5 s 的长 Job 后面排队约 1.4 s。
   生产中由应用注册表与 SQLCipher 凭据 vault 解析，实际的 D 本轮未测。

## 第 3 阶段候选排序

数字只作依据，不作自动门槛。由 Lead 在现有阶段授权内逐项取舍，涉及产品默认值的才由所有者决定；取舍结果记在[台账](plugin-platform-followup-plan-20261004.md)的第 2 阶段一节。

| 次序 | 候选 | 依据 | 建议 |
| --- | --- | --- | --- |
| 1 | 把结果摘要（SHA-256，以及 envelope 序列化）移出全局 state 锁 | 结论 5：观察到的锁不可获得区间与结果大小大致成正比，并与同尺寸 SHA-256 一致。8 MiB 的结果期间，需要 state 锁的通道 report 与请求最多约等 23 ms（未优化 234 ms），64 MiB 时约 177 ms / 1.9 s | 推荐首先做：在 `finish_execution` 取锁之前计算摘要，锁内只核对并写入。行为、协议与快照内容不变 |
| 2 | M1：按投影只构造需要的列，仍用 `MemorySourceConfig` | 结论 2、3：所有 scan 都构造全部列，而计划常只要 0–3 列；Page 上限处每次构造 61.8 MiB、62 ms | 推荐，附复评 §7.2.4 的语义验收（含 0 列投影时 `COUNT(*)` 仍由统计回答）。窄投影的内存与时间会下降，取消延迟也随之缩短 |
| 3 | JobEventHub 的凭据应答不阻塞同连接的事件推送 | 结论 8：延迟约等于等待凭据的远程 Job 数 × 解析耗时，牵连同一连接上所有 Window 的事件 | 不在原第 3 阶段清单内，由 Lead 在阶段授权内取舍；它是 Host 侧的小改动，不涉及产品默认值。生产中的实际解析耗时本轮未测 |
| 4 | M2：同一 Query 内复用已构造的列 | 结论 3：只有自连接、重复 CTE、`UNION` 会构造两次；Page 上限处多付 65 ms | 可随 M1 评估；单独做的收益面窄 |
| — | 只为变化的 Job 构造快照（dirty set） | 结论 5：无竞争时为 1,024 个 Job 调用 channel 视图不到 1.2 ms | 不采纳，没有证据显示它是瓶颈 |
| — | 拆分请求处理与快照输出（C1）、`pending` 显式上限 | 结论 6：突发下 Ack 的 p99 为毫秒级；采样的在途峰值没有随 Job 数增长（丢弃与释放时 12 / 13，高于线程数），但这不证明固定上界 | 不采纳；handle drop 突发未专测 |
| — | 准入的字节耦合、跨 Window 排队、凭据等待占 slot | 结论 7、8：都是当前设置与调度的明确行为 | 留给第 5 阶段，属于默认值与产品决策，由所有者决定；本轮只记录 |

## 环境与复跑

- 源码：`318dc378`（#590 合入后的 main）加上本分支未提交的探针。两次运行的探针源码摘要相同，均为 `2c887adc07638b3b111b24eb067858bf248eccf58b555233168a71c191458391`。
- 机器：Apple M2 Max，12 个逻辑 CPU，96 GiB 内存；Darwin 27.0.0，arm64；Rust 1.98.1，DataFusion 55.1.0。
- 构建档。两档各用独立的 Cargo target，`CARGO_BUILD_JOBS=2`，同时设置 dev 与 test profile（Cargo 只对被测 crate 使用 test profile，依赖用 dev profile）：
  - 未优化：opt-level 0，关闭调试信息，target 为 `target/runtime-probes`。
  - 优化：opt-level 3，关闭 debug assertions、overflow checks、增量编译与调试信息，target 为 `target/runtime-probes-optimized`。它仍是 test profile，不是 release profile，没有 LTO。
- 时间：未优化于 2026-10-04 12:46 UTC 开始，优化于 12:50 UTC 开始，各约 4 分钟。
- 负载：两次的 1 分钟负载开始时约 2.4，结束时 3.0 与 4.7。机器上其他程序的负载没有控制，构建与测量没有重叠。
- 原始样本：`target/runtime-probes-followup2-unoptimized.json` 与 `target/runtime-probes-followup2-optimized.json`，均未入库。
  JSON 只含 fixture 与查询的名称和合成 schema 的列名，不含路径、SQL 文本或数据。

```sh
python3 scripts/probe-plugin-runtime.py --profile unoptimized \
  --stages metadata pressure lock hub --output target/runtime-probes-followup2-unoptimized.json
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --stages metadata pressure lock hub --output target/runtime-probes-followup2-optimized.json
```

脚本的默认阶段仍是 2026-10-02 的五个，新阶段需要显式点名。合成 fixture 写在 `target/runtime-probe-fixtures/`，两档共用。
写入器是确定性的：两次运行生成的 7 个文件 SHA-256 一致，均记录在 JSON 的 `fixtureFiles` 中。

探针入口：

- [元数据表构造](../../crates/prisena-parquet/src/metadata_probes.rs)：写 fixture，在默认预算下 capture，直接对每张表的 batch 函数计时。
- [元数据 Query](../../crates/prisena-default-worker/src/host_metadata_probes.rs)：通过 Host API 在进程内服务真实 Parquet adapter。adapter 外包一层只转发的探针：在 `table_provider` 处给每张元数据表套上转发 `scan` 的计数层，给 source guard 套上计时层。构造次数因此是执行器的实际次数。分段计时见[执行器分段](../../crates/prisena-default-worker/src/query_runtime_probes.rs)。
- [通道压力](../../crates/prisena-format-plugin-host/src/operation/job_channel/tests.rs)：Host `WorkerConnection` 与进程内 lifecycle Worker。
- [状态锁](../../crates/prisena-format-worker-runtime/src/job.rs)：`JobRuntime` 的测试模块。
- [JobEventHub](../../src-tauri/src/job_events.rs)：真实 JobEventHub、进程内 lifecycle Worker 与记录型 Channel。
- [协调脚本](../../scripts/probe-plugin-runtime.py)。

## 1. 元数据表

### 1.1 默认 Open 预算实际能保留的规模

都是合成文件：不用字典，未压缩，Int64 与短 Utf8 列。`representative` 带 Page 统计与 Offset Index，其余 Page 级 fixture 只有 Column Chunk 级统计。
Column Chunk 级 fixture 每个 Row Group 1 行、16 个叶子列、每个 Column Chunk 1 个 Page，带 Page 统计。

| fixture | Row Groups × 列 | Column Chunks | Pages | 文件 | 结果 | 保留字节 | capture（优化 / 未优化） |
| --- | --- | ---: | ---: | ---: | --- | ---: | ---: |
| canonical（tracked 文件） | 12 × 15 | 180 | 888 | 346,300 | 保留 | 401,922 | 3.4 / 24.9 ms |
| representative | 32 × 32 | 1,024 | 16,384 | 14.7 MB | 保留 | 5.46 MB | 27 / 281 ms |
| pages_at_cap | 2 × 5 | 10 | 500,000 | 19.5 MB | 保留 | 148.4 MB | 0.74 / 7.6 s |
| pages_over_cap | 1 × 1 | 1 | 500,001 | 18.4 MB | 被 Page 上限拒绝 | – | 0.60 / 4.9 s |
| chunks_at_cap | 16,384 × 16 | 262,144 | 262,144 | 45.7 MB | 被单 subject 保留字节（192 MiB）拒绝 | – | 0.76 / 6.4 s |
| chunks_fit | 14,852 × 16 | 237,632 | 237,632 | 41.4 MB | 保留 | 198.9 MB | 0.81 / 9.0 s |
| chunks_over_fit | 15,459 × 16 | 247,344 | 247,344 | 43.1 MB | 被单 subject 保留字节拒绝 | – | 0.85 / 9.9 s |

在 32,768 个 Column Chunk 的样本里，每个 Column Chunk 约保留 830 B（含它的 Page 与 footer 份额）。
`chunks_fit` 与 `chunks_over_fit` 的大小按这个比例的 98% 与 102% 选定；结论只来自它们的两次实际 capture，不是线性外推。
这个界限依赖文件形状：统计更少、路径更短的 Column Chunk 保留得更多。本轮没有证明任何形状都到不了 262,144。

通过 Host API 的真实 Open（含 Job 期限、准入与 Session 预算）同样保留了 `pages_at_cap` 与 `chunks_fit`。
用时为 0.78 / 8.0 s 与 0.96 / 9.8 s，都在默认 60 s 的 Open 期限内。四个保留的 fixture 上，Open 记账的保留字节都比直接 capture 多出序列化 overview 的 1.7–5.9 KB。

### 1.2 直接构造（每张表的 batch 函数）

| fixture | 表 | 行 | Arrow 内存 | 占保留字节 | 构造（优化 / 未优化） |
| --- | --- | ---: | ---: | ---: | ---: |
| canonical | `pages` | 888 | 124 KiB | 31.7% | 0.04 / 0.32 ms |
| representative | `pages` | 16,384 | 2.0 MiB | 38.6% | 0.55 / 5.4 ms |
| representative | `column_chunks` | 1,024 | 0.25 MiB | 4.8% | 0.10 / 0.81 ms |
| pages_at_cap | `pages` | 500,000 | 61.8 MiB | 43.6% | 62.4 / 187.2 ms |
| chunks_fit | `column_chunks` | 237,632 | 52.8 MiB | 27.8% | 62.5 / 229.8 ms |
| chunks_fit | `pages` | 237,632 | 29.7 MiB | 15.6% | 28.7 / 164.9 ms |
| chunks_fit | `row_groups` | 14,852 | 1.1 MiB | 0.6% | 0.19 / 2.5 ms |

近上限 fixture 每表 3 个样本，其余 5 个。Arrow 内存是 `RecordBatch::get_array_memory_size()`。
它是每次 scan 的临时副本，不计入 Session 预算，也不经过 DataFusion 的 MemoryPool。
执行器中测得的同一次构造字节与这里完全一致：切片共享整批的 buffer，所以按 batch size 切片不会减小这份峰值。

### 1.3 Query 语料：实际构造次数与耗时

语料共 12 条，都是合成探针语句：

- `pages` 上：`COUNT(*)`；单列 `LIMIT 10`；`SELECT * LIMIT 10`；按 `row_group`、`column` 筛选后计数求和；按 `row_group` 分组排序；
- 按 `(row_group, column, page)` 的恒等自连接（每行只匹配自己，不产生笛卡尔积）；同一 CTE 在两个标量子查询中各引用一次；两个窄子查询的 `UNION ALL` 计数；
- `column_chunks` 上：路径、编码与最值字符串列的 `ORDER BY ... LIMIT 10`，以及 `COUNT(DISTINCT path)`；
- `row_groups` 全表 `ORDER BY ... LIMIT 10`；`information_schema.columns` 上三张元数据表的列。

每条在每个 fixture 上运行 5 次，经 Host 的 `submit_session_query` 提交，等待终态（每 1 ms 读一次）。
结果由 Host 领取前先核对：合成 fixture 上计数、自连接与 CTE 的结果等于 Page 数，`UNION ALL` 等于两倍；每个 fixture 上 `information_schema` 都是 42 行。

所有 fixture 上，构造次数都是：单表查询 1 次，自连接、CTE 两次引用与 `UNION ALL` 各 2 次，`information_schema` 0 次。
Run 头部的 `tables` 分别为 `pages`、`column_chunks`、`row_groups`；`information_schema` 查询为空。

计划请求的列与实际构造的列：

| 查询 | scan 的投影 | 构造的列 |
| --- | ---: | ---: |
| `pages` 的 `COUNT(*)`、`UNION ALL` 两侧 | 0 | 15 |
| `pages` 单列 `LIMIT` | 1 | 15 |
| `pages` 分组 | 2 | 15 |
| `pages` 筛选、自连接两侧 | 3 | 15 |
| `pages` 的 `SELECT *` | 15 | 15 |
| `column_chunks` 的 `COUNT(DISTINCT path)` | 1 | 17 |
| `column_chunks` 字符串 TopK | 7 | 17 |

`COUNT(*)` 的计划只有 `ProjectionExec` 与 `PlaceholderRowExec`，由统计回答，执行几乎不耗时；但为了得到统计，规划期仍构造了整表。

Page 上限（`pages_at_cap`）处的 Job 耗时（优化 / 未优化，ms）：

| 查询 | 构造次数 | 构造合计 | Job 总计 | 执行 |
| --- | ---: | ---: | ---: | ---: |
| `COUNT(*)` | 1 | 65.6 / 188.0 | 67.4 / 199.2 | 0.0 / 0.1 |
| 单列 `LIMIT` | 1 | 64.4 / 191.3 | 66.6 / 201.5 | 0.1 / 0.3 |
| `SELECT * LIMIT` | 1 | 64.9 / 199.3 | 67.7 / 211.5 | 0.1 / 0.4 |
| 筛选 | 1 | 65.0 / 187.7 | 68.9 / 215.0 | 0.4 / 10.2 |
| 分组 | 1 | 64.8 / 192.1 | 72.4 / 271.1 | 4.1 / 59.1 |
| 自连接 | 2 | 129.7 / 392.5 | 152.3 / 686.8 | 19.1 / 267.8 |
| CTE 两次引用 | 2 | 130.7 / 436.1 | 134.4 / 458.8 | 0.4 / 4.1 |
| `UNION ALL` | 2 | 129.6 / 406.2 | 132.3 / 419.1 | 0.0 / 0.1 |
| `information_schema` | 0 | 0 | 1.7 / 12.8 | 0.1 / 0.4 |

“执行”一列来自下面的分段计时。`chunks_fit` 上，两条 `column_chunks` 查询的构造约 61 / 230–236 ms，Job 为 64.6 / 261.3 ms 与 66.5 / 296.3 ms。
同一文件上 `pages` 的单次构造为 30 / 165 ms。
在 representative 与 canonical 上，所有查询的 Job 都不超过 4.7 / 35.3 ms，构造不超过 1.2 / 10.8 ms。

### 1.4 规划与执行分段

分段计时用执行器自己的步骤与配置逐段计时：SQL 到逻辑计划、逻辑优化、物理规划、执行到最后一批。
它和 Job 共用同一个 provider，但不产生 Run 的计划证据，也不保留行，所以只用来拆分，不代替 Job 的总耗时。
每条语句都是物理规划时间约等于构造时间：Page 上限处的 `COUNT(*)` 物理规划 64.7 / 191.7 ms，其中构造 64.5 / 190.2 ms。
SQL 到逻辑计划与逻辑优化合计不超过 0.7 / 4.1 ms。执行只在需要消费全部行的语句里显著：自连接 19.1 / 267.8 ms，分组 4.1 / 59.1 ms。

### 1.5 构造期间的取消

在 Page 上限处提交自连接。第一次 scan 开始时，探针在 0.01–0.02 ms 内经 Workbench 发出取消；每档 5 次：

| | 优化 | 未优化 |
| --- | ---: | ---: |
| Cancel 的 Ack | 0.06–0.10 ms | 0.23–0.26 ms |
| 取消到 Host 看到 Canceled | 132 ms | 434–466 ms |
| 第二次构造结束到 Canceled | 3.1–4.1 ms | 23–25 ms |

10 次都以 Canceled 结束，两次构造（各 63–66 / 193–223 ms）都在取消之后跑完。
原因是构造在规划中同步进行，Query 的 biased `select!` 要等规划后第一次让出才看到取消。
Ack 不受影响，但 Job 的终态最多晚一个计划里全部构造的时间。

### 1.6 源 Revision 绑定与最终核对

本地 Session 的 `table_provider`（含 `prepare_reader` 的 fstat 核对）中位数 0.03 / 0.1 ms，最慢 0.08 / 0.43 ms。
执行后 guard 的 Revision 核对为 0.002–0.009 / 0.008–0.016 ms。
所以“纯元数据 Query”在本地的源 I/O 成本可以忽略，它的成本几乎全部在数组构造里。
远程 Session 的凭据与执行后 HEAD **未测**：本轮没有可控的假远程 transport，也没有用真实 S3。

### 1.7 RSS 旁证

测试进程的峰值 RSS（`getrusage`，单调递增，包含此前所有 fixture 与测试框架）：
- canonical 后 125 / 150 MiB，representative 后 147 / 169 MiB；
- pages_at_cap 后 405 / 478 MiB，chunks_fit 后 988 / 1,018 MiB。

它只说明量级，不能归因到单次构造。

## 2. Job 通道与 Host

lifecycle 目录的 Open 声明最大响应 2 MiB。Worker 的 class 与池设置都调到允许上限：Open 并发 16、排队 1,024、结果池 1,024 个与 1,024 MiB。
Host 用默认 Job 策略（每个 Job 结果上限 8 MiB）。所有延迟都是调用者看到的调用时长；submit 还包括等待该 Job 的第一条快照。

### 2.1 准入：结果池的字节先于计数生效

每个被接纳的 Job 预留 `min(声明的最大响应, Job 的结果上限)` 字节，直到结果被领取、丢弃或过期，同时占一个 `unclaimedResults` 计数。

| 声明的最大响应 | 结果池（计数 / 字节） | 实际接纳 | 拒绝 |
| ---: | --- | ---: | --- |
| 2 MiB | 64 / 64 MiB（默认） | 32 | `CapacityExceeded` |
| 64 MiB | 64 / 64 MiB（默认） | 8 | `CapacityExceeded` |
| 64 MiB | 1,024 / 1,024 MiB（最大） | 128 | `CapacityExceeded` |
| 2 MiB | 1,024 / 1,024 MiB（最大） | 512 | `CapacityExceeded` |

插件的引擎执行操作（Query）声明 64 MiB 的最大响应，其余操作声明 2 MiB。
所以默认设置下，同一 Worker 同时被接纳（排队、运行或结果未领取）的 Query 至多 8 个，其他操作至多 32 个。
两档结果相同；这是当前设置的直接推论，本文只记录，不作为缺陷。

### 2.2 Ack 延迟与 Host 在途请求

| 阶段 | 样本 | p50（优化 / 未优化） | p99 | 最大 | Host 在途请求峰值 |
| --- | ---: | ---: | ---: | ---: | ---: |
| 接纳 512 个 Job，逐个 submit | 512 | 0.18 / 0.86 ms | 0.32 / 1.45 ms | 0.36 / 2.77 ms | 1 |
| 16 个 Job 运行时被拒绝的 submit | 209 / 191 | 0.29 / 1.25 ms | 0.44 / 3.09 ms | 0.44 / 3.62 ms | 1 |
| 8 个线程同时取消 512 个 Job | 512 | 0.90 / 3.36 ms | 1.99 / 7.08 ms | 2.31 / 8.95 ms | 8 |
| 8 个线程丢弃或释放全部结果 | 丢弃 36 / 37，释放 29 | 丢弃 0.37 / 2.27 ms，释放 0.27 / 1.30 ms | ≤0.66 / ≤4.12 ms | ≤0.66 / ≤4.12 ms | 12 / 13 |

取消突发中，最后一次调用在 59 / 222 ms 时返回，512 个 Job 全部终止只多 1 ms。
在途峰值是每 100 µs 在通道自己的锁下采样一次，更短的峰可能漏掉。
前三个阶段采样到的峰值与同时等待回答的调用者数相同（1、1、8）。丢弃与释放阶段是 12 / 13，高于 8 个线程；推测是丢弃后立即 drop 的 handle 在最后一条快照到达前，又发出了不等回答的 release，本轮没有单独验证。
在这些样本里，`pending` 没有随 Job 数增长（512 个 Job 时仍为 1 或 8）。但 handle drop 没有专测，样本也不证明在途请求有固定上界；“峰值随调用者数”只适用于上面的 submit 与 cancel 条件。

### 2.3 进度节流与事件流量

16 个运行中的 Job 每 5 ms 汇报一次进度，3 s 内平均每秒 63.8 条快照，两档相同，约等于 16 × 4。
运行时 250 ms 的节流成立，控制通道约 56 / 51 KB/s（含同期被拒 submit 的流量）。
突发时快照速率随状态变化上升：接纳阶段约 4,050 / 887 条/s，取消阶段约 10,950 / 3,149 条/s。

### 2.4 最大声明结果的收尾

64 个 Job 各返回 lifecycle Open 声明允许的最大结果 2 MiB，在 16 个 Open slot 上运行：
- 运行时自报的每次收尾（含等锁）为 6.0 / 59.8 ms（最慢 12 / 67 ms）；按第 3 节的推断，其中主要是锁内的 SHA-256。
- 这期间逐个提交它们自己时，submit 的 p50 为 6.1 / 0.7 ms，p99 为 12 / 413 ms。优化档的 p50 反而更高，推测是那里的 Job 更早进入收尾、submit 更常与收尾重叠；本轮没有单独验证。
- 64 个提交完成用 0.38 / 3.8 s，全部终止用 0.39 / 3.9 s。

### 2.5 人为 Host 停顿（仅失败形态）

16 个 Job 汇报进度时，测试持有 Host 通道的状态锁 500 ms，模拟 Host 进程整体停顿：
- 停顿开始约 15 ms 后发出的 submit 用了 495 ms，它在发送前等锁；
- Host 读线程无法递交快照，两个节流周期的 33 条快照在释放时一起到达；
- 连接保持 live，两档相同。

这只说明 Host 自身停顿的形态，不能当作普通 WebView 背压：WebView 与 JobEventHub 都不在这条读路径上。
停顿超过控制超时（默认 5 s）且已有请求在途时，按源码会以 `ControlTimeout` 让连接失效；本轮**未运行**这一情形。

## 3. 全局 state 锁

### 3.1 收尾期间锁的不可获得时间与结果大小

`JobRuntime` 在双 worker 线程的 Tokio runtime 上运行，与 Worker 进程相同。一个 Open 声明 64 MiB 最大响应，依次返回 64 KiB、1 MiB、8 MiB、64 MiB 的结果，每种 5 次。
四个量都来自外部或间接观察，生产代码没有为此插桩：
- 不可获得区间：一个观察线程对 state 锁的 `try_lock` 自旋，从第一次 `WouldBlock` 到下次拿到锁记为一段，只记超过 20 µs 的段。
  取 Adapter 返回到看到终态之间最长的一段（原始 JSON 的 `longest_hold_ms`）。
- 运行时自报的 `finalization_micros`：从请求锁到收尾结束，含等锁与收尾，不含之后的调度。
- channel 视图调用：另一个线程每 200 µs 用空的 Job 列表调用一次 `channel_view`，记录整个调用的耗时（含等锁与锁内的少量工作），取最慢一次（`waiter_longest_ms`）。
- 同尺寸 SHA-256：探针线程对同样大小的缓冲区单独计时。

| 结果 | 观察到的最长不可获得区间 | `finalization_micros` | 同尺寸 SHA-256 | channel 视图最慢调用 |
| ---: | ---: | ---: | ---: | ---: |
| 64 KiB | 0.20 / 1.96 ms | 0.20 / 1.96 ms | 0.18 / 1.88 ms | 0.04 / 1.77 ms |
| 1 MiB | 3.0 / 28.9 ms | 3.0 / 28.9 ms | 2.8 / 29.5 ms | 2.9 / 28.7 ms |
| 8 MiB | 22.9 / 234.1 ms | 22.9 / 234.1 ms | 23.9 / 236.2 ms | 22.9 / 234.0 ms |
| 64 MiB | 177.2 / 1,872.6 ms | 177.2 / 1,872.6 ms | 176.0 / 1,892.6 ms | 177.2 / 1,872.6 ms |

这些都不是锁内的精确计时：
- 观察线程自身被调度出去，或几段短锁首尾相接（例如收尾后紧接着的调度与读取），都会让一段区间偏长或被合并；观察线程每次拿到锁也会短暂占用它。
- 64 KiB 的收尾只有约 0.2 ms，与读者 200 µs 的间隔相当，最慢调用常常错过它。

1 MiB 及以上，四个量的中位数彼此相差不超过 7%，而源码中 `finish_success_locked` 正是在锁内对结果计算 SHA-256。
由此推断，大结果期间锁被占用的时间主要是这次 SHA-256。这是对本机测试构建的解释，不是性能承诺。
这段时间里，需要 state 锁的通道 report 与请求处理都要等它结束。默认 8 MiB 的结果离 5 s 的控制超时还很远，但每个大结果都会让同连接上其他 Job 的快照与 Ack 推迟相当的时间。

### 3.2 通道视图的调用耗时

已报告的 Job 都持有可领取结果。无竞争时从外部对 `channel_view` 计时，每种 5 次。
这是整个调用的耗时（取锁、在锁内为这些 Job 构造快照、返回），不是锁内的精确计时；原始 JSON 中的字段名是 `view_in_lock_ms`。

| Job 类型 | 每条事件 | 1 个 | 64 个 | 256 个 | 1,024 个 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Open 结果 | 166 B | 0.001 / 0.002 ms | 0.019 / 0.066 ms | 0.08 / 0.26 ms | 0.34 / 1.06 ms |
| Query 结果（含 Run envelope） | 1,889 B | 0.001 / 0.002 ms | 0.022 / 0.065 ms | 0.28 / 0.28 ms | 0.80 / 1.17 ms |

另测 Generation 结果（envelope 恰为 60 KiB 额度，每条事件 61,607 B）。128 个时，调用 0.21 / 0.29 ms，锁外复制 0.58 / 0.67 ms，事件封装检查 0.31 / 0.45 ms，合计 7.9 MB。
通道的 report 只为变化的 Job 发送事件，但每次都为全部已报告 Job 调用 `channel_view`，在锁内构造它们的快照（源码如此）；按这些数字，这部分不是瓶颈。

## 4. JobEventHub、凭据与跨 Window

真实 JobEventHub 与进程内 lifecycle Worker，默认 Job 策略（2 个 Open slot），记录型 Channel 记下每个事件的时刻。
远程 Open 绑定的是隔离设置目录里的匿名连接。凭据由假 `JobCredentials` 在延迟 D 之后答“不可用”（`credential-unavailable`），远程 Open 随之失败。
所以这里测的是 Hub 的等待与 slot 占用，不是 S3 读或真实凭据解析。每个条件跑 1 次；两档相差不超过 12 ms，本节的表与数字都取优化构建。

### 4.1 凭据串行与 slot 占用

| 远程 Job 数 | D | 本地 Job 开始运行 | 本地 Job 在 Worker 返回 | completed 推到 Channel | 返回到推送 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 250 ms | 未推送 | 23 ms | 255 ms | 232 ms |
| 1 | 1,000 ms | 未推送 | 23 ms | 1,003 ms | 981 ms |
| 2 | 250 ms | 252 ms | 272 ms | 505 ms | 233 ms |
| 2 | 1,000 ms | 1,004 ms | 1,024 ms | 2,006 ms | 982 ms |

时间都从第一个远程 Job 派发起算：
- 只有一个远程 Job 时，本地 Job 有空闲 slot，在 Worker 上 23 ms 就完成；但 Hub 正在等这次凭据解析，completed 事件约 D 之后才推出，中间的 running 事件被合并掉。
- 两个远程 Job 等凭据时占满 2 个 Open slot，本地 Job 排队。第一次应答（约 D）释放一个 slot 后它才运行；它的完成又要等 Hub 应答第二个远程 Job（约 2D）才推出。

Hub 的循环在 `answer_credentials` 上逐个 `await`，期间不读也不推送这个连接上任何 Window 的事件。
生产中由 `ApplicationRegistryState` 解析：先取应用注册表的锁，经 connection authority 核对连接 Revision 并预留 lease，再在锁外解析 generation。
匿名连接直接得到匿名 generation；vault-static 连接从 SQLCipher 凭据 vault 读取。Keychain、环境变量与 profile 路径已退役，不作回退。
真实的解析耗时（含注册表锁的等待与 vault 读取）本轮未测；D 越长，这个连接上的事件越晚到。

### 4.2 跨 Window 的 slot 竞争

Window A 派发 1 或 2 个持续 1.5 s 的 Open，100 ms 后 Window B 派发一个持续 10 ms 的 Open：
- A 有 1 个长 Job 时，B 在 1.4 ms 后运行，12.9 ms 后完成；
- A 有 2 个长 Job 时，B 排队到 A 的 Job 结束：1,391 ms 后运行，1,402 ms 后完成。

这是当前按共享队列与 class slot 调度的明确行为。默认 Query 并发为 1 时，任何长 Query 都会让其他 Window 的 Query 同样排队，本轮没有另测 Query。

### 4.3 附带观察：Host 拒绝凭据应答时 slot 被占到超时

调试探针时，假凭据曾返回一个不符合 wire 标识语法的错误码。Host 因此拒绝把它发给 Worker：
- Hub 立即把远程 Job 显示为失败（`invalidIdentity`）；
- Worker 上的 Job 仍在等凭据，一直占着 Open slot，直到 `credentialWaitSeconds`（默认 15 s）到期，同 Window 的本地 Job 因此排队约 15 s。

生产的 `ApplicationRegistryState` 只返回 `credential-missing`、`credential-locked`、`credential-unavailable` 等固定错误码，都符合语法。本轮没有找到能走到这一路径的生产输入；记为可能的小修复点，不作结论。

## 局限

- 都是进程内单元测试：没有启动 Worker 进程，没有 WebView，没有 release 包，也不是 x86_64。
- 远程（S3）源的凭据、HEAD 与读取都未测；生产中经应用注册表与 SQLCipher vault 的凭据解析耗时也未测。
- 优化档是 opt-level 3 的 test profile，不是带 LTO 的 release profile。
- 没有清空 OS page cache，也没有控制机器上的其他负载；负载已在 JSON 中记录。
- 每档每条元数据查询 5 个样本，近上限的直接构造 3 个；通道与 Hub 每个条件 1 次运行，延迟分布来自单次运行内的样本。
- RSS 只有测试进程的峰值，不能归因到单次构造。
- 锁与在途请求都是外部采样：锁的不可获得区间来自 `try_lock` 自旋，在途峰值每 100 µs 采样一次。生产代码没有为此插桩，所以没有锁内的精确计时，也不能证明在途请求有固定上界。
- 没有专门构造大规模的 handle drop 突发，也没有测超过控制超时的 Host 停顿。

## 检查

- `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
- `cargo test --workspace --locked`：601 passed、0 failed、10 ignored。比第 1 阶段合入时多的 4 个 ignored 就是新探针。
- `bun run default-worker:check` 通过：它在每种插件选择下做 check、单元测试与 `--all-targets` Clippy。
  新的元数据 Query 探针所在的 `plugin-parquet,query,generate` 下为 28 passed、8 ignored。
- `bun run format-host:check` 通过。
- 探针脚本通过 `python3 -m py_compile`，两档各完整运行一次，每个探针都输出了终态记录。
- `git diff --check` 与本文、台账、`docs/BUILD.md`、`CHANGELOG.md` 的相对链接检查通过。
- 改动只有测试代码、探针脚本与文档，没有生产行为变化，所以没有做原生 GUI 验收，也没有跑前端检查。
