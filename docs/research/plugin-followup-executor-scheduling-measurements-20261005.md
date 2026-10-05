# 生产 Query 线程与窗口调度测量，2026-10-05

A1/B1 已实现，本文是新实施阶段的真实测量，接续[实现](plugin-followup-executor-scheduling-20261005.md)。
历史 #594 测量/设计及 JSON 不改。线程数可配置，不改变产品默认值；A2/B2 未实施。

## 来源与方法

- 干净代码提交 `fb7fd51962906086ae55dc7a1facc7c7a96e7546`，脚本记录 `workingTreeDirty=false`（启动时）。
  实现提交为 `a2e9e0ad4929b5bedbeea0a43ac8547203ede6eb`；最终提交只给探针增加
  50/200 ms 取消时点参数，生产与 UI 相同。测量后只有报告/台账文档改动。
- 完整运行起点 UTC `2026-10-05T04:50:19.517617+00:00`，JSON 写入时间 UTC
  `2026-10-05T04:55:06.789669+00:00`（CST 加八小时）。一次预热加 5 轮，threads=1/2/4
  各在独立测试进程里运行相同的进程内与 spawned 组，非 quick，无 hold/fail 控制项伪造性能。
- harness 源摘要 `98660a1cabd42b085bea2e673a3fa56f5c1471f88239f9b79b9d346dcd8cd9bd`；JSON SHA-256
  `1c6f855740831cf227d710e3321857b8befe3ffbf741f6feb32507e9bded51eb`。原始样本在 ignored
  `target/followup5-execution-evidence/executor-scheduling-50ms-full-20261005.json`。
- release Worker 完整 SHA-256 `7b59fdba0c6691b7fa07237e3435f9aaca20c06a99376b8131ff101e6c949a66`，
  buildId `b1a7b7de12888ca2`、protocol `prisena-worker-protocol-v3`，默认 parquet 配置，
  features `plugin-parquet,query,generate`，不含 test controls；字节数 157734000。
- release binary 与优化测试 harness 都实际记录 `opt-level=3, embed-bitcode=no, strip=debuginfo`，
  无跨 crate LTO。Cargo 无额外 config/release profile；build jobs=2，独立 target、锁定依赖、离线。
  harness 不等于 release Host；spawned Worker 经真实 Host supervisor、Seatbelt 与 Hello。
- Apple M2 Max，arm64、Darwin 27.0.0，12 logical CPU、96 GiB；
  load average 起点 [3.12255859375, 2.89013671875, 2.9794921875]，结束 [3.82763671875, 3.25830078125, 3.10205078125]。
  未控制机器背景负载、未清 OS page cache，不把结果推广为 SLA。
- 每 Query 正常冻结生产 executorThreads 值，成功 Run 校验该值与真实结果；默认分区与
  `targetPartitions=1` 对照。CPU 聚合、长连接、元数据 COUNT/窄列/*、两个 CPU Query、
  多窗口队列均用真实文件与 SQL。Query execution 的测试兜底为 60 s，产品默认仍无时限。
- CPU 用 proc_pid_rusage 并对照 getrusage 校准 Mach 单位；footprint/线程每 10 ms 采样。
  Job 状态每 1 ms 观察，seen 时间是采样边界；submit/cancel call 包含 Host 调用至 Ack 返回，
  与 Worker 内部 execution/finalization、fetch/decode/claim 分开。采样不是线程上界证明。

fixture 摘要（复用既有文件，只读，无 canonical fixture 再生）：

| 文件 | bytes | SHA-256 |
| --- | ---: | --- |
| manifest.json | 3248 | `9ba3396a3cf6c7afdd84e6b218e7bb703f0f91751223bc9dceb45249c4e3bf34` |
| pages_at_cap.parquet | 19476898 | `b235f3f96dd5427ac9a2dc1c5642912cdf8f5350e5e75b8545d4b305c44f3911` |
| representative.parquet | 14727510 | `d0c4c7c67e0ed02a733239ba5644ccd0bbc537a92d93fb64b113d708a32386f9` |
| prisena-demo.parquet | 346300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |

## 同一 Query 的速度与代价

以下为 spawned release Worker 的 5 轮中位数；时间/CPU 单位 ms。CPU 是所有线程的聚合时间。

| async 线程 k | CPU 聚合 execution | CPU 聚合 CPU | 1 分区聚合 execution | 长连接 execution | 长连接 CPU |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 211.3 | 212.7 | 198.6 | 570.4 | 571.7 |
| 2 | 124.8 | 232.0 | 201.7 | 333.5 | 652.1 |
| 4 | 80.8 | 249.7 | 201.4 | 190.3 | 719.9 |

4 线程 CPU 聚合约快 2.6×，长连接约快 3×；CPU 聚合总 CPU 比 1 线程高约 17%，
长连接高约 26%。1 分区聚合在 1/2/4 线程下仍约 199–202 ms，说明分区与执行线程是
两个独立参数；本次结果只描述这组计划。对应帧默认分区约 471 KB，1 分区约 116 KB。

进程内 execution 对照（Host/harness/Worker 同进程，不能把其 CPU/footprint 当 Worker 子进程）：

| k | CPU 聚合 | 长连接 |
| ---: | ---: | ---: |
| 1 | 213.5 | 575.1 |
| 2 | 126.2 | 337.4 |
| 4 | 81.5 | 187.7 |

## 取消形成与排空

首轮在 `a2e9e0ad` 干净提交运行，harness 摘要
`6b2516b90ed4b560521e197cfaba7b3665b8d7f64f7b2d2d334a7a4f6d968a15`，原始
`executor-scheduling-full-20261005.json` 保留。观察 Running 200 ms 后发取消：
1/2 线程各 5/5 形成，取消后终态中位数 376.6 / 137.4 ms；4 线程 0/5，
因为查询先正常完成。这些 4 线程轮次不算取消通过，不纳入取消统计。

最终驱动明确支持记录 50/200 ms 时点；用同一 SQL、50 ms 补测完整各组，
不是修改 SQL 或用 hold 强行延长任务。两种模式、三种 k 的测量轮次均 5/5 确认 Running
且终态 Canceled。以下为 spawned：

| k | cancel call/Ack | cancel→terminal seen | canceled execution | cancel 后至终态 CPU | 终态后 500 ms CPU |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 0.130 | 523.4 | 581.1 | 525.9 | 0.000 |
| 2 | 0.146 | 127.0 | 182.4 | 249.0 | 0.000 |
| 4 | 0.129 | 145.8 | 197.9 | 567.6 | 0.000 |

2 线程在较早取消点减少了这次执行（182 ms，对照完整 333 ms），但终态仍晚约 127 ms；
4 线程 canceled execution 约 198 ms，与完整 190 ms 相近，取消后仍等约 146 ms。
取消 responsiveness 没有普遍解决；不改变 DataFusion 算法，不宣称一个固定取消上界。
终态后低 CPU 只说明此观察窗；任务/线程先排空与许可顺序由 SDK 计数及真实 Host guard
测试和变异检查另证，不用采样或顶层 future 返回替代。

## 两个 CPU Query 与公平队列

测试将 queryConcurrency 显式调为 2，B 在 A 被观察 Running 约 50 ms 后提交，
两者均为长连接，5/5 形成；随后恢复默认 1。以下为 spawned 中位数：

| k | A execution | B execution | 两者窗口内总 CPU | 单 slot B 短 Query seen 终态 | 两 slot B 短 Query seen 终态 |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 625.4 | 627.9 | 1252.8 | 526.3 | 2.8 |
| 2 | 355.4 | 353.0 | 1388.7 | 279.4 | 2.9 |
| 4 | 213.1 | 214.2 | 1604.9 | 139.5 | 2.8 |

两个 CPU Query 的单条执行比独跑更慢，总 CPU 随 k 增加；吞吐/响应改善伴随成本，
不据此自动提高 queryConcurrency 或 executorThreads 默认值。短 Query 的默认唯一 slot
等待仍存在；B1 轮转不会抢占 A。

公平用例在三个真正拥有 Window 中 Open 五个不同合法 Session：A1 Running，
A2/A3 已排队，再提交 B1/C1；每 Session 至多一个 Query，没有绕过 Host 限制。
两种模式、三种 k、每种 5 个测量轮次全形成且实际观察启动次序
**A1→B1→C1→A2→A3**。下表为 spawned，相对 A1 提交的 Running 观察中位数：

| k | B1 seen Running | C1 seen Running | A2 seen Running | A3 seen Running | 五条全部终态 | queued submit call/Ack |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 580.4 | 1152.6 | 1722.2 | 2310.9 | 2890.4 | 0.165 |
| 2 | 329.7 | 654.9 | 975.9 | 1306.6 | 1630.2 | 0.173 |
| 4 | 198.5 | 393.3 | 587.3 | 789.4 | 988.6 | 0.190 |

队列字段是观察时刻，不是 Worker 的精确启动时间；A1 在填充队列前已观察 Running，
数组中 A1 的后续观察约 55–60 ms 不代表它等这么久才启动。完整 order、各轮条件、
延迟数组、Ack 和 min/max 保留在原始 JSON。FIFO 效果与公平次序由真实 Host 路径确认；
窗口关闭/queued cancel/多 slot 与 policy 改变由确定性测试覆盖，不用性能探针伪造 gates。

## 线程、内存与未覆盖

全组 spawned Worker 采样峰值：

| k | 采样 peak threads | 采样 peak footprint MiB |
| ---: | ---: | ---: |
| 1 | 7 | 252.7 |
| 2 | 11 | 263.8 |
| 4 | 15 | 266.0 |

这些数只描述样本；线程有限界由 builder 的 k（最多 16）、每 runtime blocking 默认上限
512 与测试计数证明，调用线程、Host/main runtime、收尾另算，不是进程线程或 CPU 总预算。
多个 slot 同时运行会叠加 runtime；A2/B2、进程内存池/RSS watchdog 和新默认值未实施。
新组多 Open 了 Session，内存数不能与 #594 三文件组作线程改动的纯因果比较。

spawned 子进程经过 supervisor/confinement；测量末尾检查进程组被 reaped。独立 release
与新配对开发 Worker 的 Open/Document/Page/Preview/Query、Generate、loss/retry 三条
spawned 烟测分别通过（3+3）；这些都没有 native picker、WKWebView、Tauri Channel。
原生界面受锁屏阻碍，见[原生状态](plugin-followup-executor-scheduling-native-acceptance-20261005.md)。
远程 S3、release app、完整视觉矩阵不在此次测量/验收范围。
