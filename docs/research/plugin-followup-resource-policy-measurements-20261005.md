# Worker Query 资源策略真实测量，2026-10-05

本阶段实施 B2，接续[实现记录](plugin-followup-resource-policy-20261005.md)，不改 #594/#595 的历史数据。默认共享额度仍为 null，产品 Query 并发/线程/分区/内存/时限默认值不变。

## 来源与方法

- 最终干净代码提交 `03d983c0ce0f72c44c775f5890553b5171045bad`，脚本起点记录 `workingTreeDirty=false`。生产实现为 `705fc62656e3ca52b5bb710fb794955b271bda52`；`11823e4d` 仅补设置范围文案，`4de117e3`/`03d983c0` 仅修改 opt-in 测量 harness。之后改动是报告/owner docs。
- 脚本 UTC 起点 `2026-10-05T10:21:28.257764+00:00`，JSON 文件写入 UTC `2026-10-05T10:23:26.654759+00:00`（CST 加8小时）；这段包含配对 release Worker/harness 重建，不能当查询墙钟时间。每 Job 使用单调时钟记录 Ack/Running/terminal/cancel 边界。
- harness 源摘要 `65df5b335703569891893aff3382e74fe043ac919823386ed06b07193b4a1707`；原始 ignored `target/resource-evidence/resources-optimized-final.json` SHA-256 `d66eb2b9d9dc4755f36ff17a7ee1d64616eb78fa28e291cb32232042cb7f97bb`。
- release Worker SHA-256 `949f73053d752ad84f308dfe28a190f464fed485a8d69beb8df048a8e8f2d71f`，157870416字节，buildId `9ad0b5b005401080`，protocol `prisena-worker-protocol-v3`，默认 Parquet，features `plugin-parquet,query,generate`，无 hold/fail controls。
- Worker 是真实 release 子进程，经 Host supervisor、Seatbelt、Hello、真实 source descriptor 与 Job channel。Host 是优化测试 harness，没有 WKWebView/Tauri Channel/native picker。Worker/harness 均记录 opt-level3、embed-bitcode=no、strip=debuginfo，没有跨 crate LTO；独立 target、jobs2、locked/offline。harness 的 dev/test assertions/overflow/incremental 为关闭，不冒充 release Host。
- Apple M2 Max、arm64、Darwin27.0.0、12逻辑CPU、96GiB。load average 起点 `[3.220703125,3.42529296875,3.3173828125]`、结束 `[3.62255859375,3.5322265625,3.37109375]`。没有控制背景负载或清 OS cache。
- 每个组合仅一个本次观测，无独立重复或预热统计。命令不带 quick，但历史 CLI 的 rounds/executorThreads/cancelAfterMs 参数不是本 `resources` stage 的循环配置；本 stage 明确固定 k1/2/4、200ms取消、16组。不得把这些样本写成5轮中位数或性能 SLA。
- Job每1ms观察，资源 ACK/进程每50ms采样。显式 ACK 采样增加控制工作；seen边界包含采样延迟。CPU 用 proc_pid_rusage 与 getrusage 校准，测得约41.6667015ns/native unit。全窗口 CPU 只在两个CPU Query组记录 before/after；其它组保留采样时的累积CPU，不能据此宣称完整取消CPU代价。
- 所有组终态后独立读数均 `reserved=0, units=0`、无 account fault。每Job独立归零/注册释放/终态顺序另由真实 HashJoin Host guard与变异测试证明；单靠组终态的总零读数不足以替代它。

复现（从对应干净代码提交、拥有自己的 target）：

```sh
python3 scripts/probe-plugin-runtime.py --profile optimized \
  --target-dir target/resources-probes-optimized \
  --release-target-dir target/resources-release \
  --fixture-dir ../runtime-probe-fixtures \
  --output target/resource-evidence/resources-optimized-final.json \
  --stages resources \
  --resource-pressure-fixture target/resource-evidence/fixtures/reservation-pressure.parquet
```

fixtureDir 指向根仓库历史 ignored fixture，只读；复现须另起输出名，不覆盖本次/历史样本。原始 Python 脚本命令使用其完整绝对路径。

| fixture | bytes | SHA-256 |
| --- | ---: | --- |
| 旧 representative.parquet | 14727510 | `d0c4c7c67e0ed02a733239ba5644ccd0bbc537a92d93fb64b113d708a32386f9` |
| 旧 pages_at_cap.parquet | 19476898 | `b235f3f96dd5427ac9a2dc1c5642912cdf8f5350e5e75b8545d4b305c44f3911` |
| canonical prisena-demo.parquet | 346300 | `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588` |
| 新 reservation-pressure.parquet | 4655604 | `a013e1aac27fac58d5e52f12f97855a8071ff21b2425c28a6955856a53ec8ef1` |

新文件在本任务 ignored目录由DuckDB1.4.4生成：2097152行、16 Row Groups、id BIGINT和128字符payload，ZSTD，uncompressed293602304字节。生成threads2、memory_limit512MB；独立COUNT/MIN/MAX/length/footer回读及recipe/manifest留证。没有修改 canonical或旧manifest/JSON。

## 两个真实长 CPU Query

两个合法 owning Windows/不同 Sessions，并发2，真实mod4自连接COUNT得到268435456 pairs；targetPartitions=0。单位/预留在所有Query组合都真实计账，null不新增额度约束。

| k | shared MiB | A/B execution ms | 窗口总CPU ms | cohort预留peak MiB | 采样threads / footprint MiB |
| ---: | ---: | --- | ---: | ---: | --- |
| 1 | null | 699.40 / 704.25 | 1398.15 | 2.126 | 8 / 62.58 |
| 1 | 256 | 662.44 / 647.63 | 1314.53 | 2.126 | 8 / 66.99 |
| 2 | null | 365.59 / 370.48 | 1441.89 | 2.001 | 12 / 68.27 |
| 2 | 256 | 365.49 / 364.55 | 1424.35 | 2.001 | 12 / 69.59 |
| 4 | null | 229.54 / 229.13 | 1696.85 | 1.751 | 16 / 72.80 |
| 4 | 256 | 233.00 / 230.29 | 1711.36 | 1.751 | 16 / 73.77 |

6/6组形成同时Running，12条成功。k增大缩短这组墙钟、总CPU增加；null/256差异单次且固定先后、缓存/负载未控，不能因256某次更快就声称共享池提高性能。它们都是B2实现后的关闭/开启对照，不能量出相对旧main的纯因果开销。权重采样为2/4/8单位，线程数明显不等于单位/进程上界。

## 真实资源耗尽与溢写

真实2M行HashJoin使用128字符payload，k2/partitions1。

| 限额/SQL | 结果 | execution ms |
| --- | --- | ---: |
| local256/shared null，HashJoin，spill off | queryMemoryExhausted | 70.33 |
| local null/shared256，HashJoin，spill off | queryMemoryExhausted | 56.76 |
| local null/shared256，HashJoin，spill on | queryMemoryExhausted | 55.71 |
| local null/shared256，Sort，spill on | 成功，2097152 fully drained rows | 321.78 |
| 两个合法Session同时HashJoin，共享256，spill off | 两条queryMemoryExhausted，真实同时Running | 31.43 / 55.40 |

前两组分离local/shared控制项，失败code来自typed ResourcesExhausted，不解析文本猜最终scope。HashJoin开启spill仍失败，只说明本计划没有借此完成，不能承诺每个算子都能spill。Sort exact executed计划记录 actual `spill_count=3`、`spilled_bytes=294181416`、`spilled_rows=2097152`，mode/partition/node ID保留于JSON，不以配置true替代实际spill证据。它成功后继续并发压力，Worker没有被普通耗尽杀死。

local cohort峰267781004 B；shared cohort峰最终268043200 B（255.626MiB）<268435456 B。相同资源值、后续无关revision不会清cohort峰，因此后面的shared两Query峰也含之前Sort，不伪称单一Job/本组独立峰。采样reserved峰可能漏过短暂峰；严格fallible容量/回滚由账本配置和测试证明。本次真实grow overcommit未形成（读数始终false），不标为真实overcommit验收；infallible grow/暂拒/唤醒由判别性单测覆盖。

本轮Worker采样footprint最高约542.66MiB，超过256MiB共享预留额度，原因范围包括非reservation缓冲、retained Sessions和allocator缓存。本池不是RSS预算，不能把这点写成越界故障或常量footprint承诺；进程lifetime max不当作单一Job的峰值。

## 取消与源fence边界

新Session各运行一条真实长Join，partitions1，观察Running200ms后发取消，3/3形成Canceled，终态清零。

| k | cancel call/Ack ms | cancel→terminal seen ms | canceled execution ms | 重新Open后的COUNT |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 0.166 | 2.030 | 205.34 | 32768 |
| 2 | 0.112 | 6.501 | 209.08 | 32768 |
| 4 | 0.132 | 5.736 | 211.20 | 32768 |

这组计划的取消较快，不与#595的不同计划/时点作因果比较，也不声称一般取消已解决。调用线程/runtime排空边界靠配置和guard测试，采样只旁证。

**同Session取消后COUNT三次均sourceChanged；重新Open的新Session三次成功。** fixture SHA未改。Parquet reader `record_failure` 会退休 live-read fence，`prepare_reader` 会把退休fence映射为sourceChanged，取消期间读失败符合此机制。相关reader/Parquet源码相对基线未变，但没有重复旧compiled baseline的真实路径，不能单凭源码未变断言“没有B2回归”。本阶段不修改此行为；同Session恢复不算通过，需要Lead判断是否另做baseline归因/修复或调整后续验收边界。

首轮 `resources-optimized-705fc626.json` 保留，SHA `7e4cec3aac07774511eb2bc498ecb1ea454da8388c5370adb3e91b880d9b2f43`。复用首个取消的Session污染后两取消及weighted/cohort组；这些不计通过。harness改为各cancel独立Session、记录两种恢复，并要求公平/cohort CPU Query成功。第二轮 `resources-optimized-4de117e3.json` SHA `7aee1c3587bf39dadd76d592aaa43f114aeac8e42e87767b53e1f739ba91d8a2` 完成但尚未记录spill metrics；最终第三轮保留这些条件并补实际metrics。三个样本不覆盖、不合并成重复统计。

## Weighted Window 与 cohort

真实三个owning Windows、合法不同Sessions，A1 k2 Running，A2 k4 heavy、B1/C1 k1已排队后把class slots1调到3（资源容量保持4）。所有Query成功，观察起点统一到A1提交：A1约0.254ms，B1/C1约2.543/2.545ms，heavy约347.655ms。小Query先绕过，heavy待A1排空取得全部4单位；单位采样最大4。B/C几乎同一采样窗，不用微小seen差异宣称精确CPU启动顺序。固定bypass/新到Window/饥饿/多slot/cancel/close/race边界由确定性测试另外覆盖，不从一个短样本推广无等待。

另组真实A Running k4、B queued k4：把memory256→512、units4→1。ACK约0.174ms：target settings18/512/1，effective settings17/256/4，draining2。A/B成功，Run均冻结旧cohort11/settings17/256/4/weight4，queued旧k4没有被新target1卡死。A/B execution约194.31/34.99ms；最后AlreadyApplied读数cohort12/settings18/512/1、draining0、reserved0/units0、peak0（新cohort重置）。新 targetACK与真实effective分开；不会等待长Query才答ACK。

## 独立烟测与未覆盖

最终优化harness对上述release Worker和本阶段新配对开发Worker各跑3条spawned烟测，全通过：Open/Document/Page/Preview/Query、Generate、loss/Retry及进程组reap。新开发Worker编译源705fc626，SHA `67895bf8c728d2111c3519d204502be0ceb11c5acf2636f3c618d1e0d47da300`；不启动app，没有native sheet/WebView。

此测量未覆盖真实S3/凭据等待、多插件同时资源压测、无限新到Window、真实grow overcommit或RSS watchdog。credential/cohort/清理/race等有单测并明确与性能采样分开。所有原生用例仍[blocked/未运行](plugin-followup-resource-policy-native-acceptance-20261005.md)，旧#595验收不能延伸。本阶段有实际容量限制和调度代价，没有新的默认值、共享executor、进程RSS或完整CPU限额。

## #596 复核后的适用范围与取消归因补充

本报告的03d983c0/release SHA/buildId/harness和所有旧JSON绑定不变。4ed3854f修复Query-only目录scope及SettingsWindow全来源的单调采纳，3ec7f733只加强source tests；资源engine/账本/调度/Query reader生命周期未变，原资源语义测量继续适用。新catalog影响配对构建身份，旧release数字不改标为新app/Worker，也没有为docs/UI重跑完整性能probe。

19:09–19:11的[兼容前基线对照](plugin-followup-resource-policy-cancel-baseline-20261005.md)补齐此前未运行的baseline：pre-B2、B2关闭/开启共享，k1/2/4都在实际Running后200ms取消；三组同Session均sourceChanged，never-cancel与newOpen控制全部通过。此特定症状在前基线存在；具体typed reader错误未直接观察，另一个小followup仍需判别真正源变化。此前“未跑baseline”的叙述是原测量当时的界限，不是本轮最新状态。#596没有取消时绕过fence，也不把reOpen当同Session恢复。

新pair的编译/SHA/describe及三条spawned烟测见[最新原生状态](plugin-followup-resource-policy-native-acceptance-20261005.md#596-复核后的新配对与桌面检查)。该次实际console仍locked，native全部未运行；此处不延伸旧原生或把Host测量当native。
