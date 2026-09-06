# Local Parquet Open hot-path measurement

- 日期：2026-09-06。
- 状态：保留第二轮 dev/debug、第三轮正式 release 对照，并记录第四轮五场景 release 前后结果。
- 来源：测量程序的原始输出已保存为[基线 JSONL](parquet-open-hot-path-20260906-baseline.jsonl)、[优化后 JSONL](parquet-open-hot-path-20260906-after.jsonl) 和[汇总对照 JSON](parquet-open-hot-path-20260906-comparison.json)。下面的统计直接由这些原始样本计算。
- 实验入口：[measure_parquet_open.rs](../../crates/prisena-core/examples/measure_parquet_open.rs)。

## 方法与复现

下面第二轮对照的二进制使用 **dev/debug profile、aarch64**，不是 release；第三轮 release 数据单列于后。每个测量路径先预热 1 次，再取 3 次正式样本；每轮交替先执行 leaf 或 core。文件系统缓存已被预热，没有测量冷启动或 RSS。

fixture 为 100 个 Row Group，每组 1,000 个实际物理 Page，共 100,000 Page；每组只有一个 Column Chunk，唯一一列为非空 INT32，每个 Page 一行。生成器关闭 Dictionary 和压缩，采用 Parquet 2.0 Writer、1 行写入批次和 1 行 Data Page 限制。文件为 5,162,842 字节。fixture 在计时前生成，已有文件会复用而不覆盖。

在仓库根目录复现相同参数：

```bash
cargo run --locked -p prisena-core --example measure_parquet_open -- \
  --fixture /tmp/prisena-parquet-open-100k-20260906.parquet \
  --iterations 3 > /tmp/prisena-parquet-open-measurement.jsonl
```

这两次记录使用相同机器、profile、fixture 和参数；优化后配置确认复用了已有文件。重复对照时另存输出以保留基线。上述命令会使用执行时的源码；它不能替代已保存的旧版本测量。

`leaf_noop_control` 经公开 Parquet leaf 接口完成检查，然后销毁 subject 与 overview；控制接口使用空实现。`core_open_close` 经 Workbench 的实际 Open / close 接口执行，包含 capture runtime、Session 和 process admission 等组合逻辑。Open 与 close 分别计时，每次样本的 `Open + Close` 是两者相加；统计表各列分别取中位数，不将两个中位数相加。fixture 生成、结构投影与证据核对、JSON 输出都不计入这两个区间；它不是原生 GUI 的端到端打开延迟。

## 初始基线

以下均排除预热，单位为毫秒。

| 路径 | 样本数 | Open 中位数 | Close 中位数 | Open + Close 中位数 | Open + Close 最小值 | Open + Close 最大值 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `leaf_noop_control` | 3 | 3,275.266 | 2.580 | 3,277.838 | 3,266.862 | 3,310.957 |
| `core_open_close` | 3 | 4,067.082 | 2.595 | 4,070.073 | 4,035.221 | 4,175.913 |

每次样本的证据均记录 100 Row Group、100 Column Chunk、100,000 Page、32,948,795 retained-account 字节和 3,281,037 metadata-source-read 字节。retained-account 字节是现有表示计量，不能解释成实测堆内存或 RSS。

原始正式样本的 Open + Close 时间：

| Round | `leaf_noop_control` | `core_open_close` |
| --- | ---: | ---: |
| 1 | 3,266.862209 | 4,175.913291 |
| 2 | 3,310.957333 | 4,070.072958 |
| 3 | 3,277.838499 | 4,035.220583 |

同次运行两个路径的中位数差为约 792.234 ms，core 路径约高 24.17%。这个差值同时包含生命周期调度、状态与锁、准入、接口路径等差异；它不是逐个 hook 的隔离实验，不能全部归因于 hook。3 个预热后的样本只用于定位与后续对照，不足以推断 release 性能分布。

## 优化后同参数对照

以下两次记录均排除每条路径的 1 次预热，各包含 3 次正式样本。

| 路径 / 指标 | 基线中位数 ms | 优化后中位数 ms | 时间减少 |
| --- | ---: | ---: | ---: |
| leaf Open | 3,275.266 | 3,091.429 | 5.61% |
| leaf Open + Close | 3,277.838 | 3,093.894 | 5.61% |
| core Open | 4,067.082 | 3,357.397 | 17.45% |
| core Open + Close | 4,070.073 | 3,360.255 | 17.44% |

优化后原始正式样本的 Open + Close 时间：

| Round | `leaf_noop_control` | `core_open_close` |
| --- | ---: | ---: |
| 1 | 3,096.367708 | 3,408.352542 |
| 2 | 3,093.884459 | 3,360.255001 |
| 3 | 3,093.894167 | 3,359.772042 |

本次实验观察到 core Open 的中位时间减少约 709.685 ms。leaf 路径也有所减少，因此不能把 core 路径的全部改善解释为公共 runtime hook 的单独成本。两次测量的所有样本保留相同的 Row Group / Column Chunk / Page 数、retained account 和 delivered-byte 证据；这些检查证明了这里列出的工作量指标一致，不是完整语义等价性或统计显著性证明。

## 独立 hook 诊断

两次记录都另行进行了一次带计数控制器的 leaf Open；日志将其明确标为 `includedInTimings: false`，因此这组计数不属于上面的计时样本。

| 诊断字段 | 基线值 | 优化后 |
| --- | ---: | ---: |
| `checkpoints` | 2,500,617 | 101 |
| `liveChecks` | 未独立记录 | 300,611 |
| `completedUnits` / `totalUnits` | 未独立记录 | 100 / 100 |
| `readRequests` | 2,200,006 | 2,200,006 |
| `readCompletions` | 2,200,006 | 2,200,006 |
| `requestedBytes` | 3,281,037 | 3,281,037 |
| `deliveredBytes` | 3,281,037 | 3,281,037 |

基线没有单独的 `liveChecks` 字段，不能把缺失解释成零。更新后的接口将 cheap liveness checks 与 Row Group progress checkpoints 分开，进度发布次数变少不等于取消/超时检查被移除。实际 read 请求数没有减少；本轮改善不应被描述为减少了同一 fixture 的文件读取次数。

## 第三轮：release 前后对照

为 64-byte Page Header 栈预读单独保存了 [release 基线 JSONL](parquet-open-hot-path-20260906-release-baseline.jsonl)、[基线构建元数据](parquet-open-hot-path-20260906-release-baseline-metadata.json)、[正式优化后 JSONL](parquet-open-hot-path-20260906-release-after.jsonl) 与[完整对照 JSON](parquet-open-hot-path-20260906-release-comparison.json)。仅采用正式 after，未采用 prefinal。两次记录使用同一机器、fixture 和配置，每条路径 1 次预热、3 次正式样本，profile 为 **release**、架构为 **aarch64**。这组结果不能与前面的 dev/debug 时间混算为代码优化收益。

元数据记录的构建命令为 `cargo build --release --locked -p prisena-core --example measure_parquet_open`，编译器为 `rustc 1.94.0 (4a4ef493e 2026-03-02)`；同时保存了原二进制 SHA-256 `efe88b01379ad2cdad1ba005455fe420e82ebc2be9034151e116fb3e4a8aac43` 和 fixture SHA-256 `318b7c576d1ac2eb3a61a5d930e59c15fd23753aa194a6867cb60382bba21c44`。这些是该次构建的记录，当前源码重新构建可能得到不同的二进制。

正式 after 二进制 SHA-256 为 `aa77e9cf9c3c7e16ce7e67da110fa30c559d5df0ad13cbad48254383f8921acb`。复现当前 release 实现时，在前文命令中添加 `--release`，仍使用相同 fixture 与 `--iterations 3`，并另存输出。

下面的统计均排除预热；时间比为“基线中位数 ÷ 优化后中位数”。

| 路径 / 指标 | 基线中位数 ms | 正式 after 中位数 ms | 时间减少 | 时间比 |
| --- | ---: | ---: | ---: | ---: |
| leaf Open | 978.981 | 145.933 | 85.09% | 6.71× |
| leaf Open + Close | 981.021 | 148.158 | 84.90% | 6.62× |
| core Open | 1,078.091 | 153.352 | 85.78% | 7.03× |
| core Open + Close | 1,080.333 | 155.723 | 85.59% | 6.94× |

基线 Open + Close 的范围如下，保留用于检查样本差异：

| 路径 | Open 中位数 ms | Open + Close 中位数 ms | Open + Close 最小值 ms | Open + Close 最大值 ms |
| --- | ---: | ---: | ---: | ---: |
| `leaf_noop_control` | 978.981 | 981.021 | 979.064 | 993.929 |
| `core_open_close` | 1,078.091 | 1,080.333 | 1,076.949 | 1,080.508 |

正式 after 的逐轮 Open + Close 样本为：

| Round | `leaf_noop_control` ms | `core_open_close` ms |
| --- | ---: | ---: |
| 1 | 151.665874 | 172.621708 |
| 2 | 148.157917 | 155.564208 |
| 3 | 145.422708 | 155.722625 |

不计时 hook 诊断说明了读取调用与读取量之间的取舍：

| 字段 | release 基线 | 正式 after |
| --- | ---: | ---: |
| progress checkpoints | 101 | 101 |
| cheap live checks | 300,611 | 300,611 |
| read requests | 2,200,006 | 100,006 |
| read completions | 2,200,006 | 100,006 |
| requested bytes | 3,281,037 | 7,476,913 |
| delivered bytes | 3,281,037 | 7,476,913 |
| retained-account bytes | 32,948,795 | 32,948,795 |

Read 请求减少 **95.45%**，但实际交付量增加 **4,195,876 字节（127.88%）**，达到约 7.48 MB。新增交付包括 64-byte 预读取得的 payload 或同一 Column Chunk 内后续 header；相邻 Page 的预读也可能覆盖已经交付过的字节，每次真实返回都计费。实现没有把它们从预算或测量中扣除，也没有把 decoder 的 `headerBytes` 当作源读取量。

所有正式样本和独立诊断仍得到 100 Row Group、100 Column Chunk、100,000 Page 与 32,948,795 retained-account 字节；诊断 completed / total units 为 100 / 100。计数和表示量的一致性不等于完整语义等价性或 RSS 不变。原始 JSONL 保留全部预热与正式样本，不只保留中位数。

这组数据观察到第三轮实现用较少 Read 调用、较多交付字节完成该 fixture 的捕获，并降低所测 Open 时间。它不是逐个改动的隔离实验；特别是不能将同次 leaf/core 差值全部归因于单个 hook，也不能用这份大 Page 数 fixture 推断每个真实文件都会得到同样幅度的收益。

## 第四轮：显式 Page Header 统计与尾部缓冲

第四轮基线针对“header 超过 64 字节后，未缓冲的 continuation 仍有很多小 Read”建立五个显式场景。数据保存于[第四轮 before 汇总](parquet-header-scenarios-20260906/before-summary.json)；其二进制 SHA-256 为 `b89ebc986969e9e0ce4bbc9cfe370177baf1619e197804a229785225749d0c0c`。以下属于新的 **release / aarch64** 基线，不用第三轮的单场景数值替代。

正式结果保存于[第四轮 after 汇总](parquet-header-scenarios-20260906/after-summary.json) 和[完整对照](parquet-header-scenarios-20260906/comparison.json)，after 二进制 SHA-256 为 `fea7faa1f0bb77e66d4ca946418efe55fb56a2ac121416399669d0a4dabd3b79`。五个 fixture 的前后 SHA-256、源 header 统计/长度证据、结构计数和 retained bytes 均一致；每个场景分别比较同一 fixture，不跨场景计算改善幅度。

每个 fixture 都是 100 Row Group × 每组 1,000 Page、一列、每 Page 一行，共 100,000 行。新场景的 ArrowWriter 显式设置 Parquet 2.0、无 Dictionary、无压缩、`EnabledStatistics::Page`、场景指定的 `write_page_header_statistics` 和 `statistics_truncate_length(None)`；INT32 无 header stats 对照复用前轮 fixture，并重新核对源内容。关闭 header statistics 不代表关闭所有列或索引统计。测量程序读取源 Page，逐页验证统计存在性及 UTF8 min/max 长度，并核对解码行值与实际 header 长度；源和场景验证不计时。

每条路径预热 1 次，再取 3 次正式样本，leaf/core 顺序交替。下表的 header 长度为源证据中的 min = P50 = P95 = max；Read/Page 只计算 Page 扫描阶段的 Read，排除 Footer 与索引读取。带 header stats 的三个场景全部 100,000 Page 均有统计，另两个场景全部没有 header stats。

| 场景与原始 before 数据 | 实际 header 字节 | Page Read/Page | leaf Open 中位数 ms | core Open 中位数 ms |
| --- | ---: | ---: | ---: | ---: |
| [INT32，无 header stats](parquet-header-scenarios-20260906/before-int32-no-header-stats.jsonl) | 22 | 1 | 147.218 | 156.468 |
| [INT32，有 header stats](parquet-header-scenarios-20260906/before-int32-header-stats.jsonl) | 40 | 1 | 163.647 | 173.602 |
| [UTF8 40 字节，有 header stats](parquet-header-scenarios-20260906/before-utf8-40-header-stats.jsonl) | 112 | 10 | 538.887 | 578.050 |
| [UTF8 200 字节，有 header stats](parquet-header-scenarios-20260906/before-utf8-200-header-stats.jsonl) | 436 | 11 | 591.330 | 631.338 |
| [UTF8 40 字节，无 header stats](parquet-header-scenarios-20260906/before-utf8-40-no-header-stats.jsonl) | 22 | 1 | 143.685 | 152.762 |

基线证明这组显式写出的 112/436-byte header 确实超过 stack prefix，并观察到了更多 Page Read；它没有单独隔离 value width、统计解码、文件大小或每种实现成本。

正式前后结果如下，变化率为 `(after / before - 1) × 100%`，负值表示所测时间减少。

| 场景与原始 after 数据 | core Open before ms | core Open after ms | core 时间变化 | leaf Open before → after ms |
| --- | ---: | ---: | ---: | ---: |
| [INT32，无 header stats](parquet-header-scenarios-20260906/after-int32-no-header-stats.jsonl) | 156.468 | 155.339 | −0.72% | 147.218 → 146.696 |
| [INT32，有 header stats](parquet-header-scenarios-20260906/after-int32-header-stats.jsonl) | 173.602 | 174.029 | +0.25% | 163.647 → 164.996 |
| [UTF8 40 字节，有 header stats](parquet-header-scenarios-20260906/after-utf8-40-header-stats.jsonl) | 578.050 | 224.156 | −61.22% | 538.887 → 211.043 |
| [UTF8 200 字节，有 header stats](parquet-header-scenarios-20260906/after-utf8-200-header-stats.jsonl) | 631.338 | 273.589 | −56.67% | 591.330 → 256.460 |
| [UTF8 40 字节，无 header stats](parquet-header-scenarios-20260906/after-utf8-40-no-header-stats.jsonl) | 152.762 | 156.319 | +2.33% | 143.685 → 146.559 |

下面只比较 Page 扫描阶段的实际 Read 与交付字节，排除 Footer 和 Offset Index；每 Page 数值为阶段总量除以 100,000。

| 场景 | Read/Page before → after | delivered B/Page before → after | 全 Open delivered bytes before → after |
| --- | ---: | ---: | ---: |
| INT32，无 header stats | 1 → 1 | 63.95876 → 63.95876 | 7,476,913 → 7,476,913 |
| INT32，有 header stats | 1 → 1 | 63.98292 → 63.98292 | 7,493,738 → 7,493,738 |
| UTF8 40 字节，有 header stats | 10 → 2 | 112 → 319.842 | 12,525,241 → 33,309,441 |
| UTF8 200 字节，有 header stats | 11 → 3 | 436 → 576 | 45,094,551 → 59,094,551 |
| UTF8 40 字节，无 header stats | 1 → 1 | 64 → 64 | 7,717,055 → 7,717,055 |

长统计 header 的 Read 调用减少，代价是更多真实预读交付，包含 payload 或后续 header；这些字节全部计入预算。短 header 仍各为一次 Read，但不能因此称短路径没有回退：UTF8 40 字节、无 header stats 的 core Open 中位数增加 **3.56 ms（2.33%）**。其 before 三样本范围为 **151.104–153.853 ms**，after 为 **155.432–156.386 ms**，范围没有重叠；leaf 中位数也增加约 2.00%。这是此实验中可见的小幅回退，不应直接归为零成本或忽略。实验没有独立测量 allocator 次数和成本，不能把回退全部归因于 `BufReader` 构造的 malloc，也没有据此建立统计显著性或普遍性能结论。

以宽 UTF8 场景复现当前测量入口：

```bash
cargo run --release --locked -p prisena-core --example measure_parquet_open -- \
  --scenario utf8-200-header-stats \
  --fixture /tmp/prisena-parquet-header-utf8-200.parquet \
  --iterations 3 > /tmp/prisena-parquet-header-utf8-200-measurement.jsonl
```

其余场景使用原始 JSONL 中的 `scenario` 名称；同一场景的前后对照必须使用相同 fixture，并核对其 SHA-256。当前源码重新构建会运行新实现，不能替代已保存的 before 二进制和数据。

第四轮实现把固定 256-byte `BufReader` 放在 continuation 上，内部的 `Take` 同时限制 source end 与 header cap；decoder 从 prefix 继续，不重新读取或解析源头。前后数据记录了这一小幅源码变更在五个 fixture 上的取舍，未通过减少统计、截断源值或漏计预读交付来制造改善。

## 结论边界

第二轮 dev/debug 与第三轮 release 结果各自支持“在本文给定的 aarch64、预热缓存和 100,000-Page fixture 上，对应实现降低了所测 Open 时间”。第四轮补充了长统计 header 的改善及一个短 header 控制场景的小幅可见回退。各轮均不提供 RSS、标准统计显著性、冷启动、普遍文件性能或 GUI 端到端性能结论，也不替代预算、取消、资源 drain、并发准入或 native acceptance 测试。
