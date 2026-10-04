# 插件运行时成本：摘要移出 state 锁、按投影构造元数据列、凭据应答并发，2026-10-04

本文是[插件平台后续计划](plugin-platform-followup-plan-20261004.md)第 3 阶段的实现与复测记录。
第 3 阶段依据[第 2 阶段的测量](plugin-followup-runtime-measurements-20261004.md)改了三处运行时成本：
- 结果的 SHA-256 与 envelope 的传输 JSON 移到 Worker runtime 的全局 state 锁之外准备（锁内保留有界的契约校验，见“实现”）；
- M1：Parquet 的元数据表按 scan 的投影只构造需要的列；
- JobEventHub 的凭据应答与事件读取解耦。

复测沿用第 2 阶段的探针、构建档与 fixture，只是进程内测量：不是原生（WKWebView）验收，不是 spawned Worker、release 包或真实 S3 的测量，也不构成性能承诺。
原生验收另行记录，见台账第 3 阶段。第 2 阶段的记录与原始样本不改写。

## 结论

数字均为中位数，格式为“优化构建 / 未优化构建”，或“第 2 阶段 → 第 3 阶段”；构建档的定义见第 2 阶段记录。

1. **结果的 SHA-256 不再在 state 锁内计算。** 外部采样观察到的锁不可获得区间（每种尺寸 5 次；第 2 阶段 8 MiB 为 23 / 234 ms，64 MiB 为 177 / 1,873 ms）：
   - 优化档：四种尺寸的中位数都没有观察到超过 20 µs 的区间，20 个样本里只有 64 MiB 的一个观察到 0.03 ms；
   - 未优化档：64 KiB 与 1 MiB 的中位数没有观察到；8 MiB 与 64 MiB 的中位数为 0.045 与 0.063 ms，最长 0.081 ms；
   - 同期每 200 µs 调用一次 channel 视图的线程，调用耗时的中位数不超过 0.022 / 0.17 ms，最慢一次 0.25 / 0.52 ms。

   没有观察到超过 20 µs 的区间不等于锁内没有成本：锁内仍有核对与写入，Query 与 Generation 还有不超过 60 KiB 的 envelope 校验序列化（见“实现”）。
   未优化档观察到的区间也可能来自同期 channel 视图调用本身（未优化档每次约 0.1 ms），探针不能区分。
   运行时自报的收尾时长仍约等于同尺寸 SHA-256（8 MiB：23.0 / 237 ms），因为它从执行结果确定时算起，包含锁外的准备：
   哈希耗时没有从证据里消失，只是不再占锁。实测的收益来自 payload 的 SHA-256，它随结果大小增长（最大 64 MiB）。
2. **大结果的突发明显变快。** 64 个各 2 MiB 的结果在 16 个 Open slot 上收尾：
   - 全部终止从 387 ms 降到 45 ms（未优化 3.9 s → 0.5 s）；
   - 同期 submit 的 p99 从 12.3 降到 3.0 ms（未优化 413 → 21 ms）。

   但未优化档单个 Job 的收尾墙钟中位数从 60 ms 升到 104 ms。原因是 16 个摘要现在同时在 blocking pool 上计算，争用 CPU；
   以前它们在锁内一个接一个算，同时也阻塞了通道的其他请求。
3. **M1 后，窄投影与 `COUNT(*)` 几乎不再构造。** 以 Page 上限（500,000 个 Page）为例：
   - `COUNT(*)` 不构造任何列：构造从 61.8 MiB、66 ms 降到 0，整个 Job 从 67 ms 降到 1.7 ms（未优化 199 → 9.6 ms），计划仍是 `PlaceholderRowExec`；
   - 单列 3.8 MiB、4.9 ms；3 列 11.4 MiB、12 ms；`SELECT *` 不变（61.8 MiB、65 ms）；
   - 自连接的 Job 从 152 降到 47 ms，CTE 两次引用 134 → 7.8 ms，`UNION ALL` 132 → 1.7 ms。

   构造次数、Run 头的 `tables` 与计划算子，在所有 fixture、语句与轮次上都与第 2 阶段相同。
4. **构造期间的取消更快生效。** Page 上限处自连接的取消到 Canceled 从 132 降到 27 ms（未优化 460 → 98 ms）。
   取消仍要等计划里的构造做完，只是构造本身变短了。
5. **慢的凭据解析不再拖住同连接的事件。** 远程 Job 等凭据（延迟 D）时，同连接本地 Job 的完成在它返回后 0.2 ms 推出，以前要晚约 D。
   - 两个远程 Job 的凭据同时解析，各自约 D 后应答，以前是先后约 D 与 2D；
   - 本地 Job 仍要等 Open slot（约 D），这是 slot 策略，未改；
   - 跨 Window 的排队不变（留给第 5 阶段）。
6. **M2 暂缓。** 优化档 M1 之后，自连接、两次引用的 CTE 与 `UNION ALL` 仍各构造两次，但都是窄构造：
   - 主要的残余成本是自连接的第二侧，Page 上限处约 12 ms，占该 Job 47 ms 的约四分之一；
   - CTE 的两次构造（0 列与 1 列）合计 4.7 ms；`UNION ALL` 两侧都是 0 列。

   省下的这些不足以引入 Query 内逐列 memo 的生命周期与内存成本，所以不实现；若以后出现更宽的重复引用，再按本文的方法测。
7. **通道 Ack 与第 2 阶段相当。** 接纳、被拒 submit、取消突发与进度节流都没有变化。只为变化的 Job 生成快照、C1 与 `pending` 上限仍不采用（见第 2 阶段记录）。

## 实现

- **摘要移出锁**（[runtime](../../crates/prisena-format-worker-runtime/src/job.rs)）：
  - 执行结果确定后（执行时限的判断照旧只覆盖 adapter），成功结果在 Tokio 已有的 blocking pool 上准备：对原样保留的字节计算 SHA-256，并把 Query Run 或 Generation 的 envelope 序列化成结果要携带的 JSON。没有新增线程池，大摘要也不占两个 async worker。
  - 然后 `finish_execution` 取锁。identity、policy、coverage、预算、源、取消、Session、publication 与终态，都照旧在锁内核对后再写入，不信任锁外读到的状态。
  - 锁内的契约校验器（`validate_query_run_envelope_v1`、`validate_generation_result_envelope_v1`）仍会把 envelope 序列化一次来检查额度，Query 的设置校验还会序列化不超过 24 KiB 的设置快照。
    这部分有界（envelope 不超过 60 KiB），作为原子收尾的后备校验保留，本轮没有单独测量它的耗时；为移走它而新增公共契约 API 或改变 build identity 不划算。实测的收益来自 payload 的 SHA-256。
  - 准备期间到达的 cancel、源 fence 与 owner 释放仍然生效。准备不会把 envelope 序列化失败当作自己的失败：它保存序列化结果，由锁内的收尾照旧处理（Query 为普通失败，Generation 为 fail-stop）。
    只有准备本身 panic 才走新的路径：那意味着不变量被破坏，Worker 按 fail-stop 停止，而不是把一个可能已发布的结果报告为失败。所以 Generation 已 claim 后没有新的“失败但已发布”路径。
  - `finalization_micros` 从执行结果确定时算起，包含准备。生产代码没有新增计时，测试用 `#[cfg(test)]` 的钩子在准备时挂起。
- **M1**：
  - [leaf](../../crates/prisena-parquet/src/metadata_tables.rs) 为三张表各写了一个私有的逐列 builder：按 projection 的顺序构造列，同一列只构造一次，0 列时保留真实行数。越界的下标先由 Arrow 的 schema 投影报错，再构造任何东西。整表的 batch 函数保留，供旧调用使用。
  - SDK 的 [`RetainedTable::projected`](../../crates/prisena-plugin-sdk/src/adapter.rs) 把 scan 的投影交给 builder，仍规划 `MemorySourceConfig`；没有流式、缓存，也没有 filter 或 limit 下推。
  - 这只是 Parquet 局部的列 builder，不是第 4 阶段的通用列注册 helper。
- **Hub**（[job_events](../../src-tauri/src/job_events.rs)）：
  - 每个凭据应答（解析，再 supply）是连接 watch 拥有的一个任务（`JoinSet`），watch 照常读取并推送这个连接的事件。
  - 应答结果在 watch 自己的循环里处理，所以每个 Job 的事件仍是 `submitted`、progress、恰好一个终态。
  - 每个 readiness 尝试只应答一次（Workbench 只发放一次，hub 再按 watch 与 readiness nonce 去重）。
  - Job 离开 watch（终态、取消、Window 关闭、连接失效）时，它的应答被中止：未完成的解析连同它持有的东西一起丢弃，也就不会为它 supply；已经在进行的 supply 照旧由 Workbench 与 Worker 校验。watch 退役时丢弃整个集合。
  - trait 文档改为：远程 Job 都会请求凭据，匿名连接也请求（得到匿名 generation），本地 Job 不请求。
  - #592 复核修正：结束的任务按任务身份对回它的 Job，只有当前应答会被处理；当前应答 panic 时，Job 得到一次 Host failure，并在 Worker 上被取消以立即释放 slot（见 §3）。

## 环境与复跑

- 源码：实现提交 `acbe521d`（基于第 2 阶段合入的 `9b6afb32`）。两次运行的探针源码摘要都是 `3bbc721d6af2dd4de6d03935937794f921c0ffb955b1eda17b1818d6d166de58`，等于该提交。
  未优化档开始时工作区干净；优化档运行期间我在改文档，所以它记录了 `workingTreeDirty: true`，探针源码未变。
- 机器、Rust、DataFusion 与两档构建档都与第 2 阶段相同：Apple M2 Max，12 个逻辑 CPU，96 GiB；Darwin 27.0.0 arm64；Rust 1.98.1。各自独立的 target，`CARGO_BUILD_JOBS=2`。
- 时间：未优化于 2026-10-04 14:05 UTC 开始，优化于 14:08 UTC 开始，分别约 3.3 与 4.5 分钟。
- 负载：两次的 1 分钟负载开始时 2.6 与 2.9，结束时 2.9 与 2.7。机器上其他程序的负载没有控制，测量期间没有其他构建。
- 原始样本：`target/runtime-probes-followup3-unoptimized.json` 与 `target/runtime-probes-followup3-optimized.json`，均未入库。合成 fixture 的 SHA-256 与第 2 阶段逐个相同。
- 探针的变化：元数据 Query 探针改为记录 scan 实际构造的列数（`built_columns`），不再以 schema 的列数代替；直接构造探针另测 `[]`、`[0]`、`[0, 1, 2]` 三种投影。其余探针未改。
- 本文的数字绑定 `acbe521d`。#592 复核修正（`13048891`）改了 Hub 的失败处理和 `job_events.rs` 的测试，探针源码摘要因此变为 `f28a8c611dc539776db0de27a2307d46af0bd47b11e0175521d01e949ce77e30`。
  修正提交上只重测了 Hub 阶段（14:53 UTC，工作区只差文档），另存为 `target/runtime-probes-followup3-review-hub-unoptimized.json` 与 `…-optimized.json`，结果见 §3。
  其余三个阶段被测的代码只多了注释，没有重测。

```sh
python3 scripts/probe-plugin-runtime.py --profile unoptimized \
  --stages metadata pressure lock hub --output target/runtime-probes-followup3-unoptimized.json
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --stages metadata pressure lock hub --output target/runtime-probes-followup3-optimized.json
```

## 1. M1：按投影构造元数据列

### 1.1 直接构造

每张表每种投影的构造时间（优化 / 未优化）与 Arrow 内存。近上限 fixture 每种 3 个样本，其余 5 个：

| fixture | 表 | 全部列 | 0 列 | 1 列 | 3 列 |
| --- | --- | ---: | ---: | ---: | ---: |
| representative | `pages` | 0.59 / 5.28 ms，2.0 MiB | 0.00 / 0.01 ms，0 | 0.04 / 0.48 ms，0.1 MiB | 0.11 / 1.00 ms，0.4 MiB |
| pages_at_cap | `pages` | 66.90 / 188.73 ms，61.8 MiB | 0.00 / 0.00 ms，0 | 4.73 / 16.58 ms，3.8 MiB | 11.82 / 36.66 ms，11.4 MiB |
| chunks_fit | `column_chunks` | 66.24 / 283.07 ms，52.8 MiB | 0.01 / 2.22 ms，0 | 1.61 / 13.68 ms，1.8 MiB | 7.21 / 32.27 ms，5.5 MiB |
| chunks_fit | `pages` | 31.90 / 233.38 ms，29.7 MiB | 0.35 / 2.10 ms，0 | 2.43 / 18.17 ms，1.8 MiB | 4.94 / 33.08 ms，5.4 MiB |

整表构造的中位数比第 2 阶段略慢，差异不稳定：优化档 `pages_at_cap` 为 62.4 → 66.9 ms，未优化档 `chunks_fit` 的 `pages` 三个样本是 161.7、243.1、233.4 ms。
第 2 阶段同一项是 163–165 ms。执行器里的 `SELECT *` 同样构造整表，它在 Page 上限处为 64.9 → 64.7 ms（未优化 199.3 → 190.2 ms），没有变慢。所以这里不认为整表构造有回归，但样本少，也没有证明没有。

### 1.2 Query 语料

语料、轮数与第 2 阶段相同。表中为每条语句一个 Job 的构造合计、构造字节与 Job 总耗时，格式为“第 2 阶段 → 第 3 阶段”；括号内为未优化档。

Page 上限（`pages_at_cap`）：

| 查询 | 构造次数 | 实际构造列 / 表的列 | 构造字节 | 构造合计（ms） | Job 总计（ms） |
| --- | ---: | --- | ---: | ---: | ---: |
| `COUNT(*)` | 1 | 0 / 15 | 61.8 → 0 MiB | 65.6 → 0.0（188.0 → 0.0） | 67.4 → 1.7（199.2 → 9.6） |
| 单列 `LIMIT` | 1 | 1 / 15 | 61.8 → 3.8 MiB | 64.4 → 4.9（191.3 → 15.7） | 66.6 → 6.8（201.5 → 25.0） |
| `SELECT * LIMIT` | 1 | 15 / 15 | 61.8 → 61.8 MiB | 64.9 → 64.7（199.3 → 190.2） | 67.7 → 67.0（211.5 → 202.5） |
| 筛选 | 1 | 3 / 15 | 61.8 → 11.4 MiB | 65.0 → 12.1（187.7 → 37.7） | 68.9 → 15.4（215.0 → 66.3） |
| 分组 | 1 | 2 / 15 | 61.8 → 7.6 MiB | 64.8 → 8.3（192.1 → 26.6） | 72.4 → 15.0（271.1 → 110.1） |
| 自连接 | 2 | 3 / 15 | 123.5 → 22.9 MiB | 129.7 → 23.9（392.5 → 75.0） | 152.3 → 47.4（686.8 → 379.7） |
| CTE 两次引用 | 2 | 0 与 1 / 15 | 123.5 → 3.8 MiB | 130.7 → 4.7（436.1 → 15.2） | 134.4 → 7.8（458.8 → 35.6） |
| `UNION ALL` | 2 | 0 / 15 | 123.5 → 0 MiB | 129.6 → 0.0（406.2 → 0.0） | 132.3 → 1.7（419.1 → 10.6） |

237,632 个 Column Chunk（`chunks_fit`）：

| 查询 | 构造次数 | 实际构造列 / 表的列 | 构造字节 | 构造合计（ms） | Job 总计（ms） |
| --- | ---: | --- | ---: | ---: | ---: |
| `pages` 的 `COUNT(*)` | 1 | 0 / 15 | 29.7 → 0 MiB | 30.6 → 0.4（165.5 → 2.2） | 32.3 → 2.7（176.1 → 11.7） |
| `pages` 单列 `LIMIT` | 1 | 1 / 15 | 29.7 → 1.8 MiB | 29.9 → 2.6（161.7 → 17.6） | 32.1 → 4.4（171.9 → 26.1） |
| `pages` 自连接 | 2 | 3 / 15 | 59.3 → 10.9 MiB | 58.4 → 11.0（328.5 → 64.1） | 70.9 → 23.5（484.4 → 212.9） |
| `column_chunks` 字符串 TopK | 1 | 7 / 17 | 52.8 → 25.2 MiB | 61.4 → 34.7（236.0 → 134.9） | 64.6 → 38.0（261.3 → 159.0） |
| `COUNT(DISTINCT path)` | 1 | 1 / 17 | 52.8 → 1.9 MiB | 61.3 → 5.6（230.4 → 17.6） | 66.5 → 10.7（296.3 → 83.5） |

- 执行段（物理计划执行到最后一批）与第 2 阶段相当。自连接在优化档为 19.1 → 19.0 ms，未优化档为 268 → 282 ms；省下的都在构造里。
- representative 与 canonical 上，所有语句的 Job 在优化档不超过 3.8 ms（第 2 阶段 4.7 ms）；构造从最多 1.2 ms 降到 0.3 ms 以内（`SELECT *` 不变，0.6 ms）。
- 第 3 阶段的探针现在记录 scan 实际构造的列（`built_columns`）。第 2 阶段那时每次都构造整表，所以当时“构造的列”等于表的列数；这次两者不同，见表。
- `information_schema` 仍是 0 次构造。`COUNT(*)` 的计划仍是 `ProjectionExec` 加 `PlaceholderRowExec`。
- 测试进程的峰值 RSS 只作旁证：Page 上限后 405 → 380 MiB（未优化 478 → 411 MiB）。

### 1.3 语义验收

M1 的语义按[复评](plugin-architecture-assessment-20261004.md) §7.2.4 验收，都是普通单元测试：
- [语料对照](../../plugins/formats/parquet/native/src/metadata_query_tests.rs)：同一 SQL 语料分别跑在整表构造（第 2 阶段的方式）与按投影构造的表上。
  - 语料覆盖投影换序、重复列引用、空投影、表达式、筛选、聚合、`ORDER BY` 加 `LIMIT`、恒等自连接、两次引用的 CTE、`UNION ALL`、`IN` 与 `EXISTS` 子查询、可空的最值字符串和 `information_schema`。
  - 在 tracked fixture 和一个带字典页、NULL 读数、字符串统计与无统计列的合成文件上比较，配置为（batch size，并行度）=（8,192，1）、（8,192，4）与（7，3）。
    两边的行、类型、可空性与物理计划文本都相同，构造次数相同，构造字节不多于整表。
    行序：单分区时每条语句按原顺序逐行比较；多分区时，带 `ORDER BY` 的语句按原顺序比较，其余语句的顺序取决于分区交错，按行的多重集比较。
  - `COUNT(*)` 为 `PlaceholderRowExec`、0 字节；单列投影的字节不到整表的四分之一。
  - 插件实际注册的 provider 也跑同一语料。
- [leaf](../../crates/prisena-parquet/src/metadata_tables.rs) 与 [SDK](../../crates/prisena-plugin-sdk/src/adapter.rs) 的测试覆盖 `None`、空、重复、重排列与越界的投影，越界时与整表 scan 报同一个 Arrow 错误；也覆盖空表，以及 builder 返回了投影以外的列时被拒。
- [Host 测试](../../crates/prisena-default-worker/src/host_query_tests.rs)经真实 Parquet adapter 运行元数据 `COUNT(*)`：计划为 `PlaceholderRowExec`，Run 只命名 `pages`；文件在 Open 后改变时，只读元数据的 Query 仍以 `sourceChanged` 失败。

### 1.4 构造期间的取消

与第 2 阶段相同的方法：Page 上限处的自连接，第一次 scan 开始时发出取消，每档 5 次。

| | 优化 | 未优化 |
| --- | ---: | ---: |
| Cancel 的 Ack | 0.06–0.09 ms | 0.17–0.36 ms |
| 取消到 Host 看到 Canceled | 132 → 26–27 ms | 434–466 → 97–100 ms |
| 第二次构造结束到 Canceled | 3.0–4.0 ms | 23–25 ms |
| 两次构造各自 | 63–66 → 11.5–12.7 ms | 193–223 → 35–39 ms |

取消仍要等计划里的构造做完（构造在规划中同步进行），只是构造变短了。10 次都以 Canceled 结束。

### 1.5 M2：同一 Query 内复用已构造的列

M1 之后，同一 Query 内重复构造的只剩：
- 自连接两侧各 3 列。Page 上限处优化档各约 12 ms，第二次约占该 Job 47 ms 的四分之一；`chunks_fit` 处两次合计 11 ms。
- CTE 两次引用中的 1 列。两次合计 4.7 ms，另一次是 0 列。
- `UNION ALL` 两侧都是 0 列，无成本。

M2 需要一个跨 scan、限于单个 Query 的列缓存，以及它的内存上限与生命周期。按上面的数字，它在 Page 上限处最多省约 12 ms，所以本轮暂缓、不实现。
若以后的查询形状让重复构造回到几十毫秒以上，再用本文的探针重测。

## 2. state 锁与收尾

### 2.1 收尾期间锁的不可获得时间

方法与第 2 阶段 §3.1 相同，四个量都是外部或间接观察，不是锁内的精确计时：
- 观察线程对 `try_lock` 自旋，每次运行取超过 20 µs 的最长区间；
- 运行时自报的 `finalization_micros`；
- 每 200 µs 一次的 channel 视图调用，每次运行取最慢的一次；
- 同尺寸 SHA-256。

每格为“优化 / 未优化”，单位 ms，“→”前为第 2 阶段。不可获得区间与 channel 视图调用都是 5 次的中位数，括号内为第 3 阶段 5 次中的最长一次：

| 结果 | 不可获得区间 | `finalization_micros` | 同尺寸 SHA-256（第 3 阶段） | channel 视图调用 |
| ---: | --- | --- | --- | --- |
| 1 MiB | 3.0 → 0（0）/ 28.9 → 0（0.024） | 3.0 → 3.0 / 28.9 → 29.7 | 2.9 / 30.0 | 2.9 → 0.007（0.021）/ 28.7 → 0.13（0.18） |
| 8 MiB | 22.9 → 0（0）/ 234.1 → 0.045（0.066） | 22.9 → 23.0 / 234.1 → 237.2 | 22.9 / 238.9 | 22.9 → 0.001（0.008）/ 234.0 → 0.17（0.22） |
| 64 MiB | 177.2 → 0（0.030）/ 1,872.6 → 0.063（0.081） | 177.2 → 183.6 / 1,872.6 → 1,890.9 | 180.4 / 1,911.9 | 177.2 → 0.022（0.25）/ 1,872.6 → 0.13（0.18） |

- “0”表示那次没有观察到超过 20 µs 的区间。优化档四种尺寸（含 64 KiB）共 20 个样本，只有一个（64 MiB）观察到 0.03 ms。
  未优化档 64 KiB 没有观察到，1 MiB 有两个样本约 0.02 ms，8 MiB 与 64 MiB 的 10 个样本里有 9 个在 0.035–0.081 ms。
- 没有观察到不等于锁内没有成本：采样有 20 µs 的门槛，锁内的核对、写入与有界的 envelope 校验序列化都还在。
  未优化档观察到的区间也可能来自同期的 channel 视图调用（每次约 0.1 ms），这个探针不能区分是谁持有了锁。
- `finalization_micros` 仍约等于同尺寸 SHA-256：它现在从执行结果确定时算起，包括锁外的准备、等 blocking 线程与锁内的核对。所以大结果的哈希耗时仍在证据里，只是不在锁内。
- 无竞争时 channel 视图的调用耗时与第 2 阶段相当，1,024 个 Job 时为 0.35–0.70 / 1.17–1.22 ms，不在本阶段改动范围内。

### 2.2 大结果的突发与通道回归

| 阶段 | 第 2 阶段 → 第 3 阶段（优化） | 未优化 |
| --- | --- | --- |
| 64 个 2 MiB 结果全部终止 | 387 → 45 ms | 3,904 → 505 ms |
| 其间这些结果的 submit，p50 / p99 | 6.1 / 12.3 → 0.32 / 2.98 ms | 0.68 / 413 → 0.47 / 21.3 ms |
| 其间其他 submit（样本数），p99 | 1 个，6.1 ms → 2 个，0.21 ms | 2 个，121 ms → 106 个，3.24 ms |
| 单个 Job 的收尾墙钟，p50 / 最大 | 6.0 / 12.0 → 6.1 / 9.8 ms | 59.8 / 67.4 → 103.6 / 159.8 ms |
| 8 个线程取消 512 个 Job，p50 / p99 | 0.90 / 1.99 → 0.89 / 2.17 ms | 3.36 / 7.08 → 3.58 / 7.05 ms |
| 逐个接纳 512 个 Job，p50 / p99 | 0.18 / 0.32 → 0.18 / 0.32 ms | 0.86 / 1.45 → 0.89 / 2.21 ms |
| 16 个 Job 持续汇报进度 | 每秒 63.8 → 63.8 条快照 | 63.8 → 64.0 条 |

- 未优化档单个 Job 的收尾墙钟变长，是因为 16 个摘要现在同时在 blocking pool 上计算、争用 12 个逻辑 CPU。以前它们在锁内依次计算，同时阻塞通道的其他请求。整体上 64 个结果更快完成，其间的 submit 也不再等锁。
- 突发的丢弃与释放：p99 优化档 0.65 → 0.85 ms，未优化档 4.12 → 6.46 ms，Host 在途峰值 12 → 10 与 13 → 13。样本数不同（未优化档从 37 / 29 增到 85 / 85），因为其间提交的“其他 submit”更多。这些数字只作回归旁证。
- 人为 Host 停顿（仅失败形态）与第 2 阶段相同：停顿开始后发出的 submit 用 495 ms，连接保持 live。
- 准入矩阵与第 2 阶段逐项相同。

## 3. JobEventHub：凭据应答与事件读取解耦

方法与第 2 阶段 §4 相同：真实 JobEventHub、进程内 lifecycle Worker、隔离设置目录里的匿名远程连接，以及假 `JobCredentials`（延迟 D 后答“不可用”）。所以这里测的是 Hub 的等待与 slot 占用，不是 S3 读或真实凭据解析。
每个条件跑 1 次，下表取优化构建，未优化档相差不超过 4 ms。

| 远程 Job 数 | D | 本地 Job 开始运行 | 本地 Job 在 Worker 返回 | completed 推到 Channel | 返回到推送 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 250 ms | 未推送 → 2.4 ms | 23 ms | 255 → 23 ms | 232 → 0.2 ms |
| 1 | 1,000 ms | 未推送 → 1.5 ms | 23 ms | 1,003 → 23 ms | 981 → 0.2 ms |
| 2 | 250 ms | 252 → 254 ms | 274 ms | 505 → 274 ms | 233 → 0.2 ms |
| 2 | 1,000 ms | 1,004 → 1,003 ms | 1,024 ms | 2,006 → 1,024 ms | 982 → 0.2 ms |

- 本地 Job 的完成在 Worker 返回后 0.2 ms 推出，不再等任何凭据解析。
- 两个远程 Job 的凭据同时解析：两次都在约 1 ms 开始、约 D 结束，以前是先后各一次。
- 两个远程 Job 等凭据时仍占满 2 个 Open slot，本地 Job 仍要排队约 D 才运行；这是 slot 策略，未改。
- 跨 Window 不变：A 有两个 1.5 s 的长 Job 时，B 的短 Job 在约 1.39 s 后运行（第 2 阶段 1.39 s）。
- 生产中由 `ApplicationRegistryState`、connection authority 与 SQLCipher vault 解析，真实耗时仍未测。
- 复核修正后在 `13048891` 上重测：本地 Job 返回到推送 0.1–0.5 / 0.4–0.7 ms，两个远程解析仍同时开始、约 D 后结束；跨 Window 时 B 在 1.39 / 1.40 s 后运行。与上表一致。

单元测试用可控的假凭据与闸门验证生命周期，都是普通测试：
- 闸门未放行时，同连接本地 Job 的完成已推出；
- 两个远程 Job 同时开始解析，反复读取期间每个 readiness 尝试只解析一次；
- 取消、Window 关闭与连接失效时，未完成的解析被丢弃（从未完成），Job 恰好一个终态，watch 退役；
- 解析失败时，远程 Job 以 `credentialUnavailable` 失败一次。

把实现换回逐个 `await` 后，前两项都超时失败。

#592 复核后补了应答任务异常与真实 lease 的生命周期：
- **应答身份。** watch 按任务身份（Tokio 的任务 id）把结束的任务对回它的 Job，不再按任务返回的内容。只有 Job 当前的应答会被处理；被替换或已退役而中止的应答，无论以什么结束，都不影响较新的尝试或其他 Job。同一个尝试不会应答两次。
- **应答 panic。** 当前应答的任务 panic 时，该 Job 的 watch 以一次 Host failure（`workerFailure`，`credential-supply`）结束，并经已有的取消路径在 Worker 上取消它，立即释放 Open slot；Worker 随后的 Canceled 快照没有 watch 可推。
  以前 panic 被丢弃，它的记录留在 watch 里，而 Workbench 已经发出那个 readiness 尝试，Worker 要等满 15 s 的凭据等待。
  测试中两个远程 Job 的应答都 panic、占着两个 Open slot，排在后面的本地 Job 在 5 s 内完成；去掉取消后，测试在这个界限上失败。
- **成功的 lease。** 假凭据按应用注册表的方式工作：在隔离的匿名 registry 里先预留 lease，闸门放行后在锁外解析出匿名 generation。并发 watch 供给它，远程 Job 完成一次；之后源 Revision 上只剩它自己的绑定，与新建 registry 的计数（1）相同，所以 lease 随 supply 释放了。
- **晚到应答。** 解析期间撤销源 Revision（Workbench 的 `revoke_connection_revision`）：Job 恰好一次终态，晚到的解析被丢弃（从未完成），不会 supply，预留的 lease 被释放（计数回到 1）。
- **core 已覆盖的部分。** 声明的过期与 registry 层拒绝晚到结果，由 [connection_registry](../../crates/prisena-core/src/connection_registry.rs) 的 `declared_expiry_blocks_every_later_lease_request_at_the_boundary` 与 `pending_session_credential_resolution_retains_binding_and_rejects_late_result` 直接覆盖。Hub 在这两点上没有新逻辑，只是把解析放进了任务。
- 不访问正式 vault 或真实 S3，也没有为测试新增生产 backend。
- Host 拒绝供给（例如第 2 阶段 §4.3 不合语法的错误码）时的处理不变：watch 照旧以一次 Host failure 结束，Worker 仍等到凭据等待结束。这一路径没有生产可达的证据，本阶段不扩大范围。

## 局限

- 都是进程内测量：没有 spawned Worker、WKWebView、release 包，也不是 x86_64。原生验收另行记录。
- 远程（S3）的凭据、HEAD 与读取仍未测；凭据串行的改进只由假凭据与进程内 Worker 证明，真实解析耗时未测。
- 锁与在途请求仍是外部采样（`try_lock` 自旋、每 100 µs 的峰值采样），生产代码没有插桩。
- 每档每个条件 1 次运行；近上限的直接构造只有 3 个样本，整表构造的小幅差异不能区分噪声与回归。
- 没有清空 OS page cache，也没有控制机器上的其他负载；负载已在 JSON 中记录。

## 检查

最终实现 `18bc9b2a`（含 #592 复核修正；工作区只差文档）上：
- `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
- `cargo test --workspace --locked`：623 passed、0 failed、10 ignored。比第 2 阶段多的 22 个都是本阶段的新测试（实现 17 个，复核补 5 个）；ignored 仍是那 10 个探针。
- `bun run build` 通过，`bun test tests` 1431 pass。
- `wire:check`、`format-plugins:check`、`plugin-imports:check`、`frontend-selection:check`、`default-worker:check`、`format-host:check` 与 `marks:check` 通过。
  `default-worker:check` 在每种插件选择下做 check、单元测试与 `--all-targets` Clippy，覆盖 Host 层的元数据 Query 测试与语料对照。
- 真实进程冒烟（`bun run worker:build` 后 `cargo test -p prisena-default-worker --lib spawned_worker -- --ignored`）：3 passed。
- 在 `13048891` 上第一次跑全部检查时，`default-worker:check` 因 SDK 投影对照测试的批次顺序不固定而失败，`18bc9b2a` 修正（见台账）。之后重跑全部检查。
- 探针脚本：`acbe521d` 上两档各完整运行一次，`13048891` 上两档各重跑一次 Hub 阶段；每个探针都输出了终态记录。
- `git diff --check` 与相对链接检查通过。
