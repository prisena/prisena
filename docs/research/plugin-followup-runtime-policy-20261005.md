# 插件运行时策略：spawned release Worker 对照、执行器与资源策略设计，2026-10-05

本文是[插件平台后续计划](plugin-platform-followup-plan-20261004.md)第 5 阶段的记录：
同一组有界的真实 SQL，分别在测试进程内和在 Host 启动、受 Seatbelt 约束并监督的 release Worker 上运行，
并据此写出两项设计，**都未实现**。本阶段只新增一个默认 ignored 的探针、探针脚本的一个阶段和文档。
生产代码、默认值、契约与 wire、依赖与锁文件、feature、权限与 fixture 都没有改动。
它不是原生（WKWebView）验收，不覆盖 S3，也不构成性能承诺。
[第 2 阶段的测量记录](plugin-followup-runtime-measurements-20261004.md)与
[2026-10-02 的探针记录](plugin-runtime-probes-20261002.md)是各自的历史，本文不改写它们；对它们的更正写在 §2.5。

## 结论

数字为 5 轮的中位数，方括号内为最小与最大值；“进程内 / spawned”指同一工作负载的两种模式。
条件见 §2 与 §7：Apple M2 Max，提交 `895be4af`。

1. **同一 Query 在进程内与 spawned release Worker 上的执行耗时基本相同**：
   - Worker 自报的执行时间：CPU 聚合 211.8 / 209.0 ms，长连接 580.2 / 575.6 ms，元数据 `SELECT *` 54.5 / 56.3 ms。
   - 两者的 rustc codegen 选项完全相同（§2.4），所以这组对照分离的是进程边界、Seatbelt 与启动，而不是编译档。
   - 差别在别处：
     - 启动：进程内 4.9 ms，spawned 192 ms（含 `--describe`、spawn 与 Hello）；
     - 内存与线程：spawned Worker 启动时 15 MB、6 个线程，整次运行的 footprint 最大 241 MB；
     - 进程内的读数混有 Host 与测试进程，两种模式的进程读数不是同一口径。
2. **运行中的取消没有缩短这次连接。**
   - 长连接被看到 Running 约 208 ms 后发出取消：Ack 0.14 ms 返回，但 Canceled 在取消后 384 [381, 388] ms 才被看到。
   - 这段时间里 Worker 用了 390 ms CPU。被取消的这次执行共 590 ms，不比不取消时（576 ms）短。
   - 结论：取消只在执行结束时生效，结果被丢弃，终态确实是 Canceled。之后的 500 ms 里 Worker 的 CPU 为 0.00 ms；这只说明没有在空转，不能证明所有子任务都已排空。
   - 对照：执行器探针里 MemTable 上的 cross join，current-thread 下发信后 1.1 ms 就返回（§3.7）。取消多快生效取决于计划与调度，本轮没有逐算子定位。
3. **两个 Window，Query 并发为 1（默认）时，B 的短 Query 要等 A 跑完。**
   - B 的 `COUNT(*)` 只执行 1.7 ms，却在提交后 518 [512, 527] ms 才被看到 Running，也就是 A 剩余的时间。
   - 用已有设置把 `queryConcurrency` 调到 2（经 registry 下发，测试设置，不是默认值变更）后，B 在 2.8 ms 内完成。
     A 的执行（572 → 577 ms）与这段时间里 Worker 的 CPU、footprint 峰值都没有明显变化，线程数最多多 1 个。
4. **`targetPartitions` 设为 1，相对默认值（0，本机为 12）：**
   - CPU 聚合的执行 209 → 198 ms（约 −5%）；
   - 收尾 1.2 → 0.4 ms；
   - 结果帧 471 → 116 KB（计划证据随分区数增长），领取 3.5 → 1.1 ms，解码 1.0 → 0.4 ms。
   - 这次 current-thread 的自连接聚合中，多分区没有带来并行：执行期间 Worker 的线程数不增加。只是一组工作负载，不对所有计划下结论。
5. **执行器候选实验**（cfg(test)，优化档，不是生产执行器）：
   - current-thread、2 线程、4 线程下，MD5 聚合 36.3 / 18.7 / 10.6 ms，hash join 5.0 / 3.3 / 2.5 ms，热缓存 Parquet 扫描都约 1.3 ms。
   - 2026-10-02 的 debug 数字是 551 / 277 / 147 ms 等：加速倍数相近，绝对值小 15–18 倍。
6. **现有的边界都不是 RSS 上限。** spawned Worker 的 footprint：
   - 打开三个文件后从 15 MB 涨到 150 MB；其中 `pages_at_cap` 的 Session 记账是 148.4 MB，而 footprint 涨了 127 MB。
   - 在 Page 上限处执行 `SELECT *` 时，采样峰值到 222 [217, 227] MB；Query 之后 footprint 不一定回落。
   - 记账字节与进程内存是不同的量（§1.2、§3.6）。
7. **更正**（§1.1、§2.5）：
   - “一个 Query 只用一个 CPU 线程”过强：主执行在一个线程上，但嵌套的 blocking 任务与结果准备可以用到别的线程。
   - 默认 10 个、上限 76 个，是同时运行的 Job 与 retained projection 数之和，不是进程线程数的上界。
   - Tokio 的 blocking pool 默认有上限（每个 runtime 512 个线程），不是无界。
   - 第 2 阶段所说“优化档不是带 LTO 的 release profile”：release Worker 同样没有跨 crate LTO，两者的 codegen 选项相同。
8. **两项设计**（§4、§5，均未实现）：
   - 执行器：建议先评估“每个 Query 一个多线程 runtime，async worker 数 k 有界”。k 不是这个 Query 或进程的线程总数：调用线程、blocking 与收尾另算。
     drop runtime 仍要等它的任务结束，所以许可仍在任务结束之后归还；它能否让第 2 条那样的计划更快变为 Canceled 还没有验证。
   - 跨 Window 公平与进程资源预算：按 Window 轮转只改变排队次序；进程级的 Query 内存池与 CPU 预算需要新的设置与 SDK 接口。
     共享池的预留在 Query 归还许可前归零，是要另外实现并验证的不变量，不能靠 drop runtime 保证。
   - 各种上限触发时是拒绝新工作、取消 Job 还是终止共享 Worker，逐项写明。
   - 本文不提出任何默认值；给所有者的取舍见 §6。

## 1. 执行模型与资源边界（源码核对）

引用的行号取自本阶段的提交，Query、Worker runtime 与 SDK 的生产代码与第 4 阶段 `ce2ec372` 相同。

### 1.1 线程

- **Worker 主 runtime**：多线程，2 个 async worker（`crates/prisena-format-worker-runtime/src/grpc.rs` 233–238）。
  它负责协议、计时器与收尾调度，不执行 adapter；它的 blocking pool 用 Tokio 的默认上限：每个 runtime 512 个线程（tokio 1.53.1 `runtime/builder.rs` 306）。
- **Job 执行**：每个启动的 Job 用 `spawn_blocking` 在这个 pool 上运行 `adapter.execute`，直到 adapter 返回（`job.rs` 2312–2320）。
  retained projection 不排队，同样 `spawn_blocking`（`grpc.rs` 863），同时最多 4 个，超出直接回 `resource_exhausted`（`job.rs` 2082–2086）。
  - 默认设置下，同时运行的 Job 与 projection 至多 10 个（Open 2、Query 1、Generate 1、LiveRead 2、projection 4）；设置调到上限时为 76 个（16 + 16 + 8 + 32 + 4）。
  - 这是同时执行的 Job 与 projection 数，每个占一个 blocking 线程；不是进程线程数的上界。结果准备、Session 清理、gRPC，以及每个 Query runtime 自己的 blocking pool 都另算。
- **Query**：adapter 在 Job 的 blocking 线程上新建 current-thread runtime（`query_engine.rs` 190），用 `block_on` 运行一个 biased `select!`，取消在前、执行在后（204–210）。
  - DataFusion 的 `SpawnedTask::spawn` 就是 `tokio::task::spawn`（datafusion-common-runtime 55.1.0 `common.rs` 40–49）。所以分区任务与 `block_on` 在同一个 OS 线程上按 await 点交替运行：有并发，没有并行。
  - `targetPartitions` 为 0 时不设置（`query_engine.rs` 557–559），DataFusion 取可用并行度，本机为 12。
  - **嵌套的 blocking 任务**进入这个 Query runtime 自己的 blocking pool，也是默认每个 runtime 至多 512 个线程。
    在 DataFusion 55.1.0 中调用 `spawn_blocking` 的只有三处：StreamTable（datafusion-catalog `stream.rs` 387、423）、JSON 读取（datafusion-datasource-json `source.rs` 476）、object_store 的本地文件存储。
    排序与 spill 不经它：spill 写入是算子流内的同步调用（datafusion-physical-plan `spill/spill_manager.rs` 102）。
    Prisena 现有的 Query 表经 SDK 的本地读取器同步读，三条路径都不走。只读预评估与复核中“部分 sort/spill 走 `spawn_blocking`”的说法，在这个版本的源码中没有找到。
  - **结果准备**：adapter 返回后，SHA-256 与 envelope 在主 runtime 的 blocking pool 上另起任务计算（`job.rs` 2381–2405），这时执行许可仍被持有。
  - 所以“一个 Query 只用一个 CPU 线程”过强。本阶段测到的 Query 执行期间，Worker 的线程数没有增加（§3.6），但结构上一个 Query 可以用到更多线程。
- **取消与排空**：
  - Running 的 Job 被取消后：token 取消，状态变为 Canceling，排空计时开始（`job.rs` 1466–1476）。
  - adapter 返回之前，class slot 与执行许可都不归还；它们在收尾时一起释放（`release_running_resources`，3662–3681）。
  - Query adapter 返回前 drop 它的 runtime：current-thread 调度器关闭时丢弃全部 async 任务；runtime 的 blocking pool 在 drop 时无限期等待已开始的 blocking 任务（tokio 1.53.1 `runtime/blocking/pool.rs` 244–286）。
    所以“Query 的任务在归还许可之前都已结束”在今天是结构性的。这只说任务，不涉及内存预留（§5.2）。
  - 超过 `cancelDrainSeconds`（默认 30 s）仍是 Canceling，整个 Worker epoch 失败（`job.rs` 2997–3012）：这个插件在所有 Window 的 Session 一起丢失。
  - biased `select!` 只有在 runtime 再次 poll 这个 future 时才能看到取消：执行 future 先要返回 Pending，current-thread 调度器还要先跑完正在运行、尚未让出的任务。
  - 协作让出：
    - DataFusion 55 在叶子流里消耗 Tokio 的协作预算（例如 datafusion-physical-plan `memory.rs` 379 的 `cooperative`），join 与聚合的输出循环里没有。
    - 生产路径在 `enforce_batch_size_in_joins` 为真时（`query_engine.rs` 321–325）只给 `CrossJoinExec` 包上 `CooperativeExec`（`prisena-query` `lib.rs` 211–226），hash join 不在其中。
      没有连接条件与过滤的内连接，DataFusion 规划为 `CrossJoinExec`（datafusion `physical_planner.rs` 1574–1577）；等值连接在默认设置下规划为 hash join（`prefer_hash_join` 默认为真）。本轮没有记录这几次的物理计划。
  - §3.4 观察到长连接直到执行结束才变为 Canceled。长时间的 poll 与协作调度是原因候选，没有逐算子、逐任务定位；读数不能证明整个计划在结束前没有让出。

### 1.2 资源边界、触发时的动作与耦合

| 范围 | 边界（默认 / 可设范围） | 触发时 | 管什么，不管什么 |
| --- | --- | --- | --- |
| 进程：并发 | Open 2（1–16）、Query 1（1–16）、Generate 1（1–8）、LiveRead 2（1–32）、projection 4（不可设）；Query 另有同数的执行许可 | 排队等待；projection 直接拒绝 | 同时运行的 Job 数。每个 Job 内部用几个线程不管 |
| 进程：排队 | `queuedJobs` 64、每 Window 32、`queuedParametersMib` 64 | 拒绝新工作（`resource_exhausted`） | 已接纳未运行的 Job 数与参数字节 |
| 进程：未领取结果 | 64 个、64 MiB、600 s | submit 时拒绝新工作（`result pool is full`） | 每个 Job 按“声明的最大响应”与 `resultPayloadMib` 的较小者预留（`job.rs` 1324–1332、3528–3530）。Query 每个预留 8 MiB，所以默认至多 8 个 Query 同时被接纳，跨 Window 共用 |
| per-Job：结果 | `resultPayloadMib` 8（1–64）、500 行等 | 该 Job 失败或截断 | 帧大小与保留的行列。执行期内存不管 |
| per-Job：时限 | `queryExecutionSeconds` 默认空（1–86,400 s）；`cancelDrainSeconds` 30（1–300）；`credentialWaitSeconds` 15 | 时限到：取消该 Job；排空超时：终止共享 Worker | 只覆盖 adapter 的执行 |
| per-Query：内存池 | `memoryLimitMib` 默认空（无界）；`diskSpill` 默认开 | 能 spill 的算子 spill，否则该 Query 失败 | 每个 Query 一个 DataFusion 池（`query_engine.rs` 566–572），只管 reserve 了内存的算子；N 个并发 Query 的上限是 N × limit |
| per-Session、进程：保留 | `sessionRetainedMib` 256（192–512）；`processRetainedMib` 1,024；`processSessions` 32 | 新 Open 失败 | adapter 报告的保留估算，不是 RSS（§3.6） |
| 传输 | control 消息 64 KiB、bulk 消息 256 KiB、单对象 64 MiB 等 | 该请求失败 | 线上缓冲。业务内存不管 |

[`SECURITY.md`](../../SECURITY.md) 537–572 已写明：没有完整的 Worker RSS、磁盘或扫描字节上限，保留记账也不是 RSS。

**耦合**：

- **执行许可等于 Query slot**：默认 1 个，所有 Window 共用；排在它后面的 Query 等它结束或被取消（§3.5）。
- **结果预留 ↔ 准入**：未领取的结果占着池，别的 Window 的新 Query 会在 submit 时被拒。
- **凭据 ↔ slot 与许可**：远程 Job 被选中启动时，先占 slot 与许可，再等凭据（`job.rs` 2235–2269），最长 `credentialWaitSeconds`。
- **排空 ↔ 进程**：Canceling 期间 slot 与许可都不归还；§3.4 中取消直到执行结束才生效，这段时间许可一直被占着；超过排空时限则整个 Worker epoch 失败。
- **队列**：每个 Worker 进程一个，按提交顺序首个适配（`job.rs` 2205–2275）。
  class 已满或没有许可的 Job 被跳过，后面别的 class 的 Job 可以先启动；同一 class 内先来先服务，不按 Window 区分。

## 2. 方法

### 2.1 两种模式

- **进程内**：`HostedPlugin::start`。真实 Parquet adapter 由 Worker runtime 在测试进程里服务，经两对 Unix socket 上的 gRPC lane 连接 Host。
- **spawned**：`HostedPlugin::spawn`。
  - Host 的 `FormatCapabilitySupervisor` 对 `PRISENA_SMOKE_WORKER` 指向的二进制做 `--describe`、`posix_spawn`、Seatbelt confinement 与 Hello，并像应用那样注册连接；
  - 源文件由 Host 打开后以描述符交给 Worker。
- **两种模式都**：经 `prisena-core` Workbench 提交、轮询、领取。第二个 Window 是同一 `ProcessWorkbenchRuntime` 上新建的 Workbench，与第一个共享注册表与连接。
- **串行与清理**：两种模式在一个测试里依次运行，并持有 spawned 测试共用的串行锁。
  - 采样线程与第二个 Window 都在插件之前 drop，失败路径同样如此。
  - 测试最后断言测试进程没有残留的 Worker 子进程。
  - 运行前后 `$TMPDIR` 下 `prisena-worker-*` scratch 目录的数目相同（17 个，都是 2026-10-04 的旧目录），说明本阶段启动的 Worker 都删除了自己的 scratch。

### 2.2 工作负载

每项先预热 1 轮，再测 5 轮。

列名与期望值取自真实文件（DuckDB 读取）：

- `representative`：32,768 行，`c00`…`c15` 为 BIGINT（第 k 列为 `行号 × 31 + k`），`t00`…`t15` 为 VARCHAR；
- `pages_at_cap`：100,000 行、500,000 个 Page；
- demo：6,000 行。

| 名称 | Session | SQL 的形状 | 校验 |
| --- | --- | --- | --- |
| `pages_count`、`pages_narrow_limit`、`pages_star_limit` | `pages_at_cap` | 元数据表 `pages` 的 `COUNT(*)`、`SELECT page … LIMIT 10`、`SELECT * … LIMIT 10`（第 2 阶段语料的名称） | 500,000；10 行 |
| `cpu_aggregation` | `representative` | 按 `c00 % 64` 自连接（64 个桶各 512 行，共 16,777,216 对），聚合为 64 行，`SUM(a.c01 + b.c02)` | 64 行；对数与总和等于 DuckDB 的结果 |
| `long_join` | `representative` | 按 `c00 % 4` 自连接后 `COUNT(*)`（4 个桶各 8,192 行，共 268,435,456 对） | 268,435,456 |
| `running_cancel` | `representative` | `long_join`：看到 Running 200 ms 后，若仍是 Running 就取消 | 只有取消前确认仍是 Running、终态为 Canceled 的才计为取消形成；先完成的记为未形成，不计入 |
| `two_windows` | A：`representative`；B：demo | A 跑 `long_join`；看到 Running 50 ms 后，B 在第二个 Window 提交 `COUNT(*)` | B 提交前与提交返回后各确认一次 A 仍是 Running，才计为竞争形成。A、B 的结果都校验 |

- **设置对照**（只作测试设置）：
  - `cpu_aggregation` 每轮交替跑默认设置与 `queryEngine.targetPartitions = 1`，后者经 Query 设置快照提交；
  - `two_windows` 先在默认并发 1 下跑，再经 registry 的 `apply_worker_job_settings` 把 `queryConcurrency` 设为 2（revision 1）跑一遍，最后恢复默认（revision 2）。
- **执行时限兜底**：每个 Query 的冻结策略带 60 s 执行时限，生产默认没有时限。
  它让卡住的运行以失败结束而不是一直占着；本次没有任何 Query 接近它。
- **取消点与竞争点**：取消在被看到 Running 后约 200 ms 发出，第二个 Window 约 50 ms 后提交；`long_join` 单独约 576 ms。
  第一次 quick 校验用的是 `c00 % 8`（约 309 ms），取消后的余量偏小，正式运行前加长；quick 与正式样本没有混用。
  正式运行中，两种模式下取消与竞争都是 5 轮全部形成。

### 2.3 计时与进程读数

- **Job 状态**：每 1 ms 轮询一次 Workbench 快照（Host 读取 Worker 经 Job 通道推送的最新快照）。
  “看到 Running / 终态”是采样得到的上界，含通道推送与轮询间隔；不是精确的排队或 Ack 边界。
- **调用耗时**：submit 与 cancel 直接计调用时长，两者都包含一次到 Worker 的往返。
- **Worker 自报**：`execution_micros` 是 adapter 执行的时长，`finalization_micros` 是收尾（含结果准备）的时长。
- **领取、解码与 claim**：fetch（经 bulk lane 取回结果）、解码（Arrow IPC）与 claim 分开计时，都不计入“看到终态”。
- **CPU 时间**：`proc_pid_rusage(RUSAGE_INFO_V4)` 的 user 加 system。
  - 这两个字段的单位是 Mach 时间单位，不一定是纳秒，所以先实测：对测试进程忙等 300 ms，用 `getrusage` 对照。
  - 实测每单位 41.6675 ns，即 24 MHz 计时基准的 125/3。若按纳秒读，CPU 会少算约 41.7 倍。
  - spawned 模式记 Worker 子进程（`measured_*`）与测试进程（`harness_*`，Host 与测试代码）；进程内只有测试进程一个读数，混有 Host、测试代码与 Worker runtime。
- **内存与线程**：
  - 采样线程每 10 ms 读一次 `ri_phys_footprint`、`ri_resident_size` 与 `proc_pidinfo` 的线程数；`peak_*` 是区间内采样的最大值，短于 10 ms 的 Query 可能没有样本。
  - `ri_lifetime_max_phys_footprint` 单调累计，只在阶段检查点记录，不归到单项工作负载。
  - 线程数包含空闲的 pool 线程（Tokio 的 blocking 线程空闲 10 s 才退出），只是当时存在的线程数，不是某个 Query 用了几个线程。

### 2.4 构建与绑定

- **探针源码**：提交 `895be4af1e5af4bc51702098d7cb29855afbf40e`，工作区干净；探针摘要 `ebed2e684a5ade188f1981c18897f03bb8816fe4eeef85712c24c0f5887ef3a0`。
- **release Worker**：
  - 构建：`bun run scripts/build-worker.ts --config build-configs/default.json --release`，即 parquet、Query、Generate，没有 test controls；独立 target `target/runtime-probes-release`；`CARGO_BUILD_JOBS=2`、离线、`--locked`。
  - 产物：157,739,536 B，SHA-256 `3df08339a1e4486f34bcb499c4d2d0759a445c0a25aa33034dfb26c7f7ea08fa`；`--describe` 的 buildId `6dc498b34453fff7`，协议 `prisena-worker-protocol-v3`，插件 `parquet`。
  - 脚本先清掉这个 crate 的产物，所以 verbose 日志里有编出这个二进制的那次 rustc 调用。
  - 同一 Worker 源码在 quick 校验时编出的二进制 SHA-256 相同。
- **测试 harness**：优化档的 test profile（dev 与 test 都设 opt-level 3、关闭调试信息、debug assertions、overflow checks 与增量编译），独立 target `target/runtime-probes-optimized`。
- **两边实际传给 rustc 的 codegen 选项**（由 verbose 日志解析）：
  - 都只有 `-C opt-level=3 -C embed-bitcode=no -C strip=debuginfo`，没有 `-C lto`、`-C codegen-units`、`-C debuginfo`、`-C debug-assertions`、`-C overflow-checks`、`-C panic` 或 `-C incremental`。
  - 所以两边都按 rustc 文档的默认值：非增量构建 16 个 codegen unit，并在这些 unit 之间做 crate 内的 thin LTO；没有调试信息，debug assertions 与 overflow checks 关闭，`panic=unwind`。
  - 对照本阶段两次完整的预热构建日志：两边共有的 308 个编译单元中，只有 `anyhow` 不同，它在 release 中只作构建依赖，按 opt-level 0 编译。
  - 工作区没有 `[profile.release]`，没有任何 Cargo 配置文件，环境中也没有 `RUSTFLAGS`。
  - 剩下的差别是 harness 编入了 cfg(test) 的测试代码，而且 Host 与测试代码就在同一个进程里。
- **工具链**：rustc 1.98.1（`48a229ce`，LLVM 22.1.8），cargo 1.98.1，DataFusion 55.1.0。
- **fixture**：`pages_at_cap.parquet` 的 SHA-256 为 `b235f3f9…`，`representative.parquet` 为 `d0c4c7c6…`，demo 为 `78c20112…`，与第 4 阶段复测所用的文件相同（manifest 的 FNV-1a 逐个校验）。
  完整摘要在 JSON 的 `spawnedFixtureFiles` 中。

### 2.5 对第 2 阶段构建档表述的更正

[第 2 阶段记录](plugin-followup-runtime-measurements-20261004.md)的“环境与复跑”与“局限”两处写道，优化档“不是 release profile，没有 LTO”“不是带 LTO 的 release profile”。
这句话暗示 release 有 LTO，并不成立：

- 本仓库的 release 构建同样没有跨 crate LTO（§2.4）；
- 用当前工具链，优化档与 release Worker 对每个运行时 crate 传给 rustc 的 codegen 选项相同。

第 2 至第 4 阶段的优化档数字用的是同一套脚本设置，但当时没有记录 verbose 日志，所以这里只能说明当前的同一设置会得到什么选项，不对当时的构建另作断言。
优化档仍然是 test profile，不是 release 产物：它编入测试代码，Host 也在同一进程里。
历史记录与原始样本保持原样。

## 3. 结果

### 3.1 启动、Open 与空闲

| 项目 | 进程内 | spawned |
| --- | ---: | ---: |
| 启动到可用（单次） | 4.9 ms | 191.9 ms |
| Open `pages_at_cap`（单次，Host 接受源到 claim，Open 每 5 ms 轮询） | 808.8 ms | 792.3 ms |
| Open `representative` / demo（单次） | 34.0 / 8.3 ms | 37.0 / 5.8 ms |
| 空闲 500 ms 的 CPU | 测试进程 0.59 ms | Worker 0.34 ms，测试进程 0.95 ms |

### 3.2 元数据（`pages_at_cap`）

单位 ms。“看到终态”从 submit 开始计；Worker 执行与收尾是自报值。

| Query | 看到终态：进程内 | 看到终态：spawned | Worker 执行：进程内 | Worker 执行：spawned | Worker CPU（spawned） |
| --- | ---: | ---: | ---: | ---: | ---: |
| `COUNT(*)` | 1.69 [1.33, 2.78] | 2.30 [1.24, 3.26] | 0.68 [0.64, 0.87] | 0.98 [0.78, 1.70] | 1.37 [1.15, 2.15] |
| 窄列 `LIMIT 10` | 6.2 [5.4, 6.3] | 6.3 [5.4, 7.0] | 4.5 [4.3, 4.6] | 4.9 [4.6, 5.1] | 5.3 [5.0, 5.5] |
| `SELECT * LIMIT 10` | 55.4 [55.0, 55.9] | 57.3 [56.0, 58.2] | 54.5 [53.1, 54.8] | 56.3 [54.6, 57.0] | 56.8 [55.1, 57.4] |

- 两种模式下，收尾都是 0.2–0.3 ms，fetch 0.6–0.9 ms，解码与 claim 各约 0.2 ms；结果帧 60–74 KB，主要是计划证据。
- 与第 4 阶段的进程内复测相当（经 Host 的 Job：`COUNT(*)` 1.3 ms、窄列 6.2 ms、`SELECT *` 56.7 ms；第 4 阶段的计时方式是 submit 到终态、1 ms 轮询）。
- spawned 下 `COUNT(*)` 看到终态的中位数多 0.6 ms，但两边的范围重叠，5 个样本不足以说明有差别。

### 3.3 CPU 聚合与 `targetPartitions`

| 指标 | 默认分区：进程内 | 默认分区：spawned | 1 个分区：进程内 | 1 个分区：spawned |
| --- | ---: | ---: | ---: | ---: |
| 看到终态（ms） | 214.3 [213.5, 215.1] | 210.9 [210.1, 214.2] | 201.6 [200.7, 203.3] | 199.4 [198.4, 200.3] |
| Worker 执行（ms） | 211.8 [211.0, 212.8] | 209.0 [208.2, 212.4] | 200.4 [199.2, 202.3] | 197.8 [197.2, 199.5] |
| 收尾（ms） | 1.3 | 1.2 | 0.4 | 0.4 |
| 结果帧（KB） | 471.2 | 471.1 | 115.9 | 115.9 |
| fetch / 解码（ms） | 3.5 / 1.0 | 3.5 / 1.0 | 1.1 / 0.4 | 1.1 / 0.4 |
| 测得的 CPU（ms） | 214.7（整个测试进程） | 210.2（Worker） | 202.5（整个测试进程） | 198.3（Worker） |

- Worker 的 CPU 时间与墙钟时间相当，采样到的线程数不变（spawned 7 个）：执行期间平均只有一个线程在算。
- 1 个分区在两种模式下都快约 5%；更大的差别在结果：12 个分区的计划证据让结果帧变成 4 倍，收尾、领取与解码随之变慢。
- `long_join` 单独运行：执行 580.2 [576.9, 591.1] / 575.6 [570.7, 586.9] ms；Worker CPU 576.7 ms；结果帧 356 KB。

### 3.4 运行中取消

| 指标 | 进程内 | spawned |
| --- | ---: | ---: |
| 看到 Running 到发出取消（ms） | 204.2 [201.2, 210.0] | 208.4 [200.2, 210.1] |
| 取消调用返回（Ack，ms） | 0.13 [0.12, 0.14] | 0.14 [0.13, 0.16] |
| 取消到看到 Canceled（ms） | 382.0 [379.2, 391.9] | 384.3 [381.1, 388.2] |
| 被取消这次的 Worker 执行（ms） | 587.6 [583.3, 597.9] | 590.5 [585.4, 596.6] |
| 取消到终态之间的 CPU（ms） | 390.1（整个测试进程） | 390.0 [385.7, 395.6]（Worker） |
| 终态后 500 ms 的 CPU（ms） | 0.78（整个测试进程） | 0.00 [0.00, 0.09]（Worker） |

- 5 轮都在取消前确认仍是 Running，终态都是 Canceled，结果被丢弃。
- 但被取消的执行不比完整执行（576 ms）短：取消没有缩短这次执行，Worker 一直算到连接结束才返回，执行许可也一直被占着。
  长时间的 poll 与协作调度是原因候选（§1.1），没有逐算子定位；读数不能证明整个计划在结束前没有让出。
- 终态之后，Worker 在 500 ms 内的 CPU 为 0：没有留下空转的任务。这不能证明所有子任务都已排空：不占 CPU 的等待看不出来，进程的后台活动也会混进读数。
- 第 2 至第 4 阶段测过构造元数据表期间的取消（Page 上限处的自连接：优化档 132 ms，第 3、4 阶段按投影构造后 20–27 ms）。
  那里等的是规划期内的构造，与这里执行期的计算是两种情况。

### 3.5 两个 Window 与 `queryConcurrency`

时间都从 B 的 submit 开始计；5 轮都确认 B 提交前与提交返回后 A 仍是 Running。

| 指标 | 并发 1：进程内 | 并发 1：spawned | 并发 2：进程内 | 并发 2：spawned |
| --- | ---: | ---: | ---: | ---: |
| B 被看到 Running（ms） | 521.9 [514.8, 535.9] | 518.4 [512.1, 526.5] | 0.23 | 0.25 |
| B 被看到终态（ms） | 523.4 [516.3, 538.9] | 520.0 [513.7, 529.6] | 2.91 [2.47, 3.28] | 2.82 [2.80, 3.28] |
| A 被看到终态（ms） | 521.8 | 518.4 | 518.8 | 523.4 |
| B 的 Worker 执行（ms） | 1.55 | 1.73 | 1.42 | 1.75 |
| A 的 Worker 执行（ms） | 574.0 [570.2, 584.8] | 572.2 [570.1, 585.4] | 576.6 [570.3, 590.5] | 576.7 [573.0, 590.0] |
| 区间内测得的 CPU（ms） | 582.0 | 575.6 | 583.8 | 579.9 |
| 采样的线程数峰值 | 12 | 6 | 13 | 7 |

- 并发 1 时，B 在 A 结束的同一个轮询里被看到 Running，等待约等于 A 剩余的时间。
  默认设置下，任何 Window 的短 Query 都可能排在别的 Window 的长 Query 后面，等上整个剩余执行时间。
- 并发 2 时，B 立即运行；A 的执行没有可见的变慢。原因是这台 12 核机器上同时只有两个线程在算，B 又只有 1.7 ms。
  两个都是长的 CPU 密集 Query 时，代价是两个核同时被占、内存峰值叠加。本轮没有测这种情况，不能外推。
- 设置下发（registry → Worker Ack）0.2–0.3 ms。

### 3.6 内存与线程（spawned Worker）

| 检查点 | footprint | lifetime max | 线程 |
| --- | ---: | ---: | ---: |
| 启动后 | 15.0 MB | 15.0 MB | 6 |
| 打开三个文件后 | 149.6 MB | 149.6 MB | 7 |
| 元数据 Query 后 | 226.5 MB | 226.5 MB | 7 |
| CPU 工作负载后 | 239.9 MB | 239.9 MB | 7 |
| 取消后 | 240.8 MB | 240.8 MB | 6 |
| 两个 Window 后 | 195.7 MB | 241.0 MB | 7 |

- **记账与实际内存**：打开 `pages_at_cap` 让 footprint 涨了 127 MB，而它的 Session 保留记账是 148.4 MB。
  记账是 adapter 报告的估算，与进程内存不是同一个量，两者谁大取决于结构。
- **Query 的瞬时内存不在任何记账里**：在 Page 上限处执行 `SELECT *` 时，采样峰值为 222 [217, 227] MB，比 Open 之后高约 70 MB。
  Query 之后 footprint 不一定回落（分配器保留），后来又降到 196 MB。
- **进程内模式**：同样的检查点在 84–311 MB 之间，含 Host、测试代码与 Worker runtime，只作旁证，不与上表直接比较。
- **线程**：spawned Worker 在所有 Query 期间的采样峰值是 6–7 个，12 个分区的 Query 也一样；并发 2 时多 1 个。

### 3.7 执行器候选实验（cfg(test)，优化档）

现有的 [Query 执行器探针](../../crates/prisena-default-worker/src/query_runtime_probes.rs)在本次运行中以优化档执行，代码未改：

- 262,144 行，4 个输入分区，`targetPartitions=4`，batch 8,192，引擎内存上限 512 MiB，关闭 spill；
- 只换 Tokio 执行器；
- 数据是 MemTable 与 ListingTable，不是插件的受控读取器，也不经 Host。

它的记录里写死的 `"profile": "test debug (unoptimized)"` 标签已经过时，以 JSON 顶层的 `profile`（optimized）为准。

| 工作负载（ms） | current-thread | 2 线程 | 4 线程 | 2026-10-02 debug（current / 2 / 4） |
| --- | ---: | ---: | ---: | ---: |
| MD5 聚合 | 36.33 [35.66, 36.75] | 18.73 [17.95, 18.90] | 10.58 [10.08, 11.01] | 551 / 277 / 147 |
| 等值 hash join | 4.96 [4.52, 5.23] | 3.25 [3.22, 3.41] | 2.49 [2.46, 2.68] | 80 / 47 / 34.5 |
| 热缓存 Parquet 扫描 | 1.27 [1.19, 1.39] | 1.24 [1.19, 1.31] | 1.25 [1.09, 1.38] | 22.9 / 16.0 / 14.5 |

大 cross join 在开始 50 ms 后由另一线程发信取消：

| 指标（ms） | current-thread | 2 线程 | 4 线程 |
| --- | ---: | ---: | ---: |
| 发信到 Query future 返回 | 1.09 [0.25, 2.26] | 0.10 [0.07, 0.10] | 0.08 [0.07, 0.08] |
| 发信到 runtime drop 完成 | 1.11 [0.26, 2.28] | 0.62 [0.39, 0.85] | 1.18 [0.81, 1.41] |

- CPU 密集的聚合随线程数接近线性加速（1.9 倍、3.4 倍），扫描没有收益。
- 这个 cross join 在 current-thread 下 1.1 ms 内返回，§3.4 的插件 Query 却要等到执行结束。
  这个 cross join 走的正是包上 `CooperativeExec` 的生产路径（§1.1），hash join 不在其中；这与两者的差别一致，但只是原因候选，本轮没有逐算子定位。
- 多线程下，顶层 future 在 `block_on` 线程上，所以取消在 0.1 ms 内被看到；但 runtime 的 drop 仍要等每个 worker 线程完成当前的 poll，长时间的 poll 会拉长这一段（设计 A，§4）。

## 4. 设计 A：Query 执行器（未实现）

### 4.1 要解决的问题

- **CPU 密集的 Query 只能用一个核**：§3.3 中 Worker 的 CPU 时间与执行时间相当；§3.7 的 cfg(test) MD5 聚合在 4 线程下快 3.4 倍。
- **多分区在一个线程上交替**：在这次 current-thread 的自连接聚合中，默认 12 个分区比 1 个分区慢约 5%，结果帧大 4 倍（§3.3）。
  仅凭这一组差别，不对所有计划下结论。
- **取消不一定缩短执行**：§3.4 的长连接一直算到结束才变为 Canceled（原因候选见 §1.1）。

### 4.2 候选

**A1：每个 Query 一个多线程 runtime，async worker 数有界（建议先评估）**

- **“有界”指什么**：只指这个 runtime 的 async worker 数 k（`worker_threads(k)`），不是这个 Query 或进程的线程总数。另算的有：
  - 调用 `block_on` 的 Job 线程：顶层 future 在它上面运行，计划中直接由顶层 future 驱动的部分也在它上面计算；
  - 这个 runtime 自己的 blocking pool：默认至多 512 个线程，可用 `max_blocking_threads` 收紧；
  - adapter 返回后，在主 runtime 上的结果准备。

  需要总 CPU 预算时，要按实际执行的各个阶段，核算这些线程能同时运行多少，以及 blocking 的上限。
- **接口**：
  - 新的引擎设置，暂名 `queryEngine.executorThreads`，默认 1，不改默认值。
    值为 1 时仍用今天的 current-thread builder，不是换成只有 1 个 worker 的多线程 runtime：两者的线程数与调度都不同。
  - 经现有的 Query 设置快照声明、校验与冻结。它改变 Parquet 与 CSV 的 Query 设置 schema，所以 catalog 摘要、Browser Mock 录制与设置 UI 要一起更新。
  - SDK 的 `plugin_support` 增加按 k 构建 Query runtime 的函数：k 为 1 时返回 current-thread runtime，大于 1 时返回 `worker_threads(k)` 的多线程 runtime。
    Query adapter 用它代替 `current_thread_runtime("query")`；Open、Preview 与 Page introspect 不变。
- **任务的所有权**：
  - runtime 归 adapter 的 `execute` 调用所有，DataFusion 用 `tokio::spawn` 派生的任务都在它上面，它在 `execute` 返回前 drop。
  - 多线程 runtime 的 worker 线程也由它自己的 blocking pool 运行，drop 时同样等它们退出（§1.1）。
  - 所以 Query 的任务仍在 adapter 返回前结束，许可仍在那之后才归还，顺序与今天相同。内存预留不在此列，见 §5.2。
- **许可**：一个 Query 仍只持有一个执行许可，却可能同时用 k 个 worker，加上调用线程与 blocking 线程。
  要让并发 Query 的 CPU 占用受控，需要设计 B 的 CPU 预算（例如许可按 k 计数，并把调用线程与 blocking 的上限算进去），或者让 k 受 `queryConcurrency` 约束。
- **取消、失败与 epoch**：
  - 取消在 `block_on` 线程上的 `select!` 里观察，不再与 worker 上的执行争同一个线程：§3.7 中 future 0.1 ms 内返回。
  - 之后 drop runtime，要等 worker 线程完成当前的 poll。§3.7 中为 0.6–1.2 ms；长时间的 poll 会长得多。
    所以 A1 能否让 §3.4 这类计划更快变为 Canceled，要用那个工作负载实测。若改用不等待的 `shutdown_background` 提前归还许可，就会在线程仍在计算时把许可交给下一个 Query；本设计不采用。
  - Canceled 仍在 adapter 返回后发布；排空超时仍让 epoch 失败；任务 panic 经 DataFusion 的 JoinError 成为 Query 失败，与今天的 `queryExecutionFailed` 相同。
- **代价**：每个 Query 新建 k 个线程（未测）；并发 Query 之间没有工作窃取；内存池仍按 Query 计。

**A2：进程共享、有界的 Query runtime（不推荐作为第一步）**

- 线程总数有界，在 Query 之间共享。
- 但 DataFusion 把分区任务派生在当前 runtime 上，Prisena 无法按 Query 追踪它们。
  取消只能丢弃顶层 stream，abort 要到下一次让出才生效，没有结构性的“这个 Query 的任务都结束了”。
- 按 Query 确认排空，只有两个可行性候选，都没有验证：
  - DataFusion 55 的 `JoinSetTracer`：
    - 进程全局，只能设置一次（datafusion-common-runtime `trace_utils.rs` 92、110）；
    - 只作用于经 `trace_future`、`trace_block` 派生的任务，即 `SpawnedTask` 与 DataFusion 的 `JoinSet`（`common.rs` 48、60，`join_set.rs` 69–117）；
    - 直接调用 Tokio 派生的代码与 object_store 的 blocking 读取不经过它；
    - 它能否把 Query 身份带到每个任务上、并据此确认排空，也没有证明。
  - 给 ExecutionPlan 包一层：只看得到经过这一层的 `execute` 与流，看不到算子内部另行派生的任务，不能单凭它数清所有子任务。
- Query 之间的公平由 Tokio 调度决定，没有按 Query 的 CPU 配额。

**取消响应（与 A1、A2 独立）**：让长时间的执行循环让出控制，例如在 Prisena 自己的扫描里按批消耗协作预算。
这只在从扫描拉数据的地方有效。§3.4 的原因候选之一是 hash join 不在协作包装之内（§1.1）；若属实，那里需要 DataFusion 或计划层面的支持。
先用一个判别性的探针确认插件 Query 在哪里长时间不让出，再决定。

**不做**：

- 抢占与时间片：DataFusion 没有安全的中途挂起点。
- 线程卡住时只停这一个 Job：线程无法安全回收，兜底仍是 epoch 失败。

### 4.3 建议验收

- 在 release Worker 上复跑本阶段的 spawned 探针与执行器探针：CPU 聚合与长连接的耗时，Worker 的 CPU、footprint 与线程数，取消到终态的时间不劣于今天。
- 判别性测试：一个 Query 的子任务持有 guard，取消后，在 Host 看到 Canceled 之前 guard 已经释放。A2 下这一条最难成立。
- 线程与许可边界：用配置和测试中的计数证明，进程线程的采样只作旁证。
  - 配置：k 与 blocking 上限写在 runtime 的构建参数里（`worker_threads`、`max_blocking_threads`）。
  - 计数：测试用 Tokio 稳定的 `on_thread_start` / `on_thread_stop` 统计每个 Query runtime 启动过的线程，并与许可计数对照。
    调用 `block_on` 的 Job 线程、额外的 blocking 线程与结果准备都要明确算进去。
  - `executorThreads = 1` 时，测试断言用的仍是 current-thread builder，行为与今天相同。

## 5. 设计 B：跨 Window 公平与进程资源预算（未实现）

### 5.1 B1：同一 class 内按 Window 轮转

- **接口**：调度器内部改动，不改协议与设置。
  - Worker 为每个 class 维护按 owner Window 划分的子队列，空出 slot 时从上次之后的下一个 Window 取；
  - 准入上限不变。
- **资源所有权与许可**：不变；一次选择仍在 state 锁内完成。
- **语义**：
  - 只改变排队中 Job 的启动顺序，运行中的 Query 不被抢占。
  - A 排着多个 Query 时，B 的 Query 插到 A 的下一个之前。
  - 对“一个长 Query 占住唯一许可”无效：§3.5 中 B 等待的是 A 正在运行的 Query。
- **失败、取消与 epoch**：不变。
- **验收**：
  - A 先排 3 个、B 后排 1 个时，B 在 A 的第二个之前启动；
  - 取消或关闭 Window 后，子队列一致；
  - 每 Window 的上限仍然成立。
- 这是产品行为（启动次序）的变化，由所有者决定。

### 5.2 B2：进程级 Query 资源预算

- **内容**：
  1. **共享 Query 内存池**：一个 Worker 进程内的所有 Query 共用一个 DataFusion `MemoryPool`（例如 `FairSpillPool`），总额由新的 Worker 设置给出；每个 Query 的 `RuntimeEnv` 引用它。今天 N 个并发 Query 的上限是 N × limit，且默认无界。
  2. **CPU 预算**：与 A1 配合，许可按 k 计数，申请 k 个 worker 的 Query 消耗 k 个单位；调用线程与 blocking 的上限按 A1 另行核算。
  3. **结果预留可见**：Settings 写明“同时被接纳的 Query 上限 = 池字节 ÷ 每个 Query 的预留”。
- **接口**：
  - `WorkerJobSettingsV1` 增加字段，Worker policy 的 schema 摘要随之改变。Host 与 Worker 出自同一次构建，所以兼容；Settings 的界面、校验与文档要同步。
  - Query adapter 要拿到进程级的池，需要 SDK 暴露一个进程资源句柄，这是新的 SDK 接口。
  - 接口要写明谁拥有、谁持有：
    - 共享池的生命周期归 Worker 进程，由 Query engine 持有；
    - 每个 Query 的 `RuntimeEnv` 持有指向同一底层池的 `Arc`，或持有转发到该池的 Query 记账包装；这是共享所有权，不是 Rust 借用。DataFusion 55.1.0 的 `RuntimeEnv::memory_pool` 与 `RuntimeEnvBuilder::with_memory_pool` 都使用 `Arc<dyn MemoryPool>`（`runtime_env.rs` 75、403）；
    - 这个 Query 的预留由它自己的算子与流持有。
- **归还不变量**（要实现并验证，不是现成的结构保证）：一个 Query 在共享池里的预留，在它归还执行许可、报告终态之前归零。
  - drop runtime 只结束任务，不保证每个持有 `MemoryReservation` 的对象都已释放。
    例如 hash join 把 build 侧连同它的 reservation 缓存在计划节点里（datafusion-physical-plan `joins/hash_join/exec.rs` 194–211、759）：计划的 Arc 还在，预留就还在。
  - 所以 adapter 返回前，要 drop 这个 Query 的 SessionContext、物理计划与所有流。
    结果与计划证据只以 Arrow 批和纯数据带出，不得引用计划、流或 reservation，也就不能把 Query 的预留带过终态。
  - 验证：给每个 Query 包一层只记账、转发到共享池的池，收尾前断言这个 Query 的预留为 0；再用判别性测试证明，结果或证据意外持有计划时断言会失败。
    断言失败时的动作（让这个 Query 失败、停止 Worker，或只记录）由实现时决定。
- **各种上限触发时的动作**（台账要求写明是拒绝新工作、取消 Job 还是终止共享 Worker）：
  - 池耗尽：能 spill 的算子 spill；不能的让这个 Query 失败（DataFusion 的 ResourcesExhausted），不影响其他 Job，不终止 Worker。
  - 准入：仍在 submit 时拒绝新工作。
  - 执行时限：取消这个 Job（已有设置）。
  - 排空超时：终止共享 Worker（已有）。
  - 可选的 RSS 看门狗（Host 像本探针一样采样 Worker 的 footprint）：软阈值拒绝新工作；硬阈值终止共享 Worker，该插件所有 Window 的 Session 都会丢失。必须由所有者明确选择。
- **局限**：池只管 reserve 了内存的算子。元数据表的 `MemorySourceConfig` 批次、扫描缓冲、解码器与 Session 保留都不计入，所以它仍然不是 RSS 上限。
  例如 §3.6 中 `SELECT *` 期间 footprint 高约 70 MB；第 2 阶段测得这张表整表构造为 61.8 MiB。
- **验收**：
  - 两个并发 Query 的预留之和不超过总额；
  - 池耗尽只让申请的 Query 失败；
  - 取消、失败与成功三种终态之前，这个 Query 的预留都已归零；
  - Worker footprint 的采样作为旁证。

## 6. 给所有者的取舍

这些都是现有设置的默认值或新方向，本文只列证据与代价，不提出数值。

- **`queryConcurrency`**（默认 1）：
  - 提高到 2 后，§3.5 中短 Query 不再等长 Query（520 → 2.8 ms），在这组负载里没有看到代价。
  - 两个长的 CPU 密集 Query 同时运行时，CPU 与内存峰值会叠加，未测。
  - 每多一个并发 Query，就多一个 DataFusion 内存池；默认无界。
- **`queryExecutionSeconds`**（默认无时限）：
  - 设了时限，超时的 Query 走取消的路径。但这不给其他 Window 的总等待一个固定上界：
    - 计时从 adapter 启动算起，不含排队的时间；
    - 超时后还要排空，许可要等 adapter 返回才释放；§3.4 中取消直到执行结束才生效；
    - 排空超过 `cancelDrainSeconds` 时终止共享 Worker，这个插件所有 Window 的 Session 一起丢失。
  - 合法的长 Query 也会因此失败。
- **`targetPartitions`**（默认 0，即可用并行度）：
  - 在这次 current-thread 的自连接聚合中，1 个分区快约 5%，结果帧小 4 倍；只是一组工作负载，不对所有计划下结论；
  - 但改它会改变计划文本与证据；采用多线程执行器（A1）后也要重新测，那时多个分区才可能带来并行。
- **`memoryLimitMib`**（默认无界）：§3.6 的 footprint 只覆盖这几个 fixture，不足以给出默认值。
- 是否进入设计 A1 与 B1、B2，以及 RSS 看门狗采用哪种动作。

## 7. 环境与复跑

- **机器**：Apple M2 Max，12 个逻辑 CPU，96 GiB 内存；Darwin 27.0.0，arm64。
- **时间与负载**：2026-10-04 18:57 UTC 开始（北京时间 2026-10-05 02:57），含两次增量构建约 3 分钟。
  1 分钟负载开始时 1.8、结束时 2.2；机器上其他程序的负载没有控制。构建与测量没有重叠。
- **原始样本**：`target/runtime-probes-followup5-optimized.json`，未入库；两次 quick 校验另存，未混入。
  JSON 只含工作负载与 fixture 的名称、构建事实与读数，不含路径、SQL 文本或数据。

```sh
# 先用 metadata 阶段生成 fixture（target/runtime-probe-fixtures/），之后：
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --stages spawned query --output target/runtime-probes-policy.json
```

探针与脚本：

- [运行时策略探针](../../crates/prisena-default-worker/src/host_policy_probes.rs)；
- 共用的 [spawned Worker 测试辅助](../../crates/prisena-default-worker/src/host_query_tests/spawned_worker.rs)；
- [探针脚本](../../scripts/probe-plugin-runtime.py)。

## 8. 局限

- **Host 一侧**：是优化档的测试二进制，不是 release app；没有 WKWebView、Tauri Channel 或 JobEventHub，测试直接驱动 Workbench。
- **覆盖**：只有本机 arm64；没有 S3，没有长时间运行，也没有真实用户数据。
- **样本**：每项 5 轮，Open 与启动只有 1 次。没有清 OS page cache，没有控制机器负载。
- **采样**：状态与内存都是采样：状态 1 ms，内存与线程 10 ms，峰值可能漏掉。lifetime max 单调累计，不归到单项。
- **两种模式的读数口径不同**：进程内的 CPU、内存与线程含 Host 与测试代码；spawned 的 `harness_*` 是测试进程，不是 release app。
- **取消**：只观察到取消直到执行结束才生效。长时间的 poll 与协作调度只是原因候选，算子与任务都没有插桩，读数不能证明整个计划在结束前没有让出。
- **两个 Window**：只测了“长 Query + 短 Query”；两个长的 CPU 密集 Query 同时运行的代价没有测。
- **执行器实验**：MemTable 与 ListingTable，不是插件的受控读取器；它的记录标签写死为 debug。

## 9. 检查

- `cargo fmt --all -- --check` 通过。
- `bun run default-worker:check` 通过：用 worktree 自己的 target，`CARGO_BUILD_JOBS=2`、离线，`CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_TEST_DEBUG=0`、`CARGO_INCREMENTAL=0`。
  它在每种插件选择下做 check、单元测试与 `--all-targets -D warnings` 的 Clippy；Clippy 会编译 ignored 的探针。
  测试合计 491 passed、0 failed、65 ignored，新探针在编译了 parquet 与 Query 的 4 种选择里各计 1 个 ignored。
- 探针脚本通过 `python3 -m py_compile` 与 `--help`。
- spawned 阶段先在未提交的工作区跑了两次 quick 校验，再在 `895be4af`（工作区干净）上做一次预热加 5 轮的完整运行；所有 Query 都通过结果校验，没有残留的 Worker 子进程。
- `git diff --check` 与本文、台账、`docs/BUILD.md`、`docs/PLUGINS.md`、`docs/ARCHITECTURE.md`、`CHANGELOG.md` 的相对链接检查通过。
- 改动只有测试代码、探针脚本与文档，没有生产行为变化，所以没有做原生 GUI 验收，也没有跑前端与 workspace 全量检查。
