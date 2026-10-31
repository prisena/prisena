# 通用存储浏览器：默认切换前的性能与 parity 证据（WP-P）

日期：2026-10-31 至 2026-11-01。

**状态**：测试环境的性能证据与 parity 对照，**不是原生应用验收**，也不授权切换默认路径。所有时延都在 Host 进程内测到“核心已发布、测试 sink 已应用”为止；Tauri Channel 传输与 WebView 渲染不在其中（第 2.8 节）。D8 数值已于 2026-10-31 由 owner 授权委托采纳，可由测量修正；本文给出依据测量的修正建议与已做的调整。

- 计划与卡片：[执行计划](storage-browser-execution-plan-20261029.md) §2（D8）、WP8/WP9 卡片、§9（双轨开关）；map [#912](https://github.com/prisena/prisena/issues/912)。
- 数值来源：[ADR-0238 D8](../decisions/0238-revise-storage-browser-contract-v2.md)、`crates/prisena-core/src/workspace_browser/policy.rs`、[ARCHITECTURE](../ARCHITECTURE.md) 的 Storage Browser 各子节、[SFTP](../SFTP_CONNECTIONS.md) 与 [FTPS](../FTPS_CONNECTIONS.md) 连接指南。
- 代码基线：main `893bc680`（WP11b 合并后）加本分支 `sb/wpp-performance`。

<!-- WPP-SUMMARY -->

## 1. 环境

| 项 | 值 |
| --- | --- |
| 机器 | Apple M2 Max（Mac14,6），12 核，96 GiB |
| OS | macOS 27.0.1（26A434），arm64，APFS（区分大小写：否） |
| 工具链 | rustc 1.98.1（`rust-toolchain.toml`） |
| 构建 profile | 主数据：`cargo test --release`（opt-level 3，无 LTO，codegen-units 16）。`storage-browser-measurements` feature 打开计数分配器与 Local 调用计数，只用于对照类测量；FSEvents 时延用不带该 feature 的 release 构建 |
| 容器 | Docker Desktop 29.3.1（linux/arm64）；SFTP：OpenSSH 10.3p1；FTPS：Pure-FTPd 1.0.54、ProFTPD 1.3.9c |
| 负载 | 机器同时运行其他 Agent 的构建；每批次前后的 `uptime`、`pgrep -x cargo/rustc` 与 mds/fseventsd CPU 记录在 `target/wpp-checks/runs*/load.log`。测量期间 load average 约 2–7；Spotlight 的 `mds` 全程约占 1 个核心（与本测量无关的索引）。新旧两种模式在同一批次里交替顺序运行，比较是同负载下的相对值 |

<!-- WPP-ENV-LOAD -->

## 2. 方法

### 2.1 新旧路径与进程隔离

- **旧路径**：`SelectedWorkspaceRegistry`（RootSource），按前端 `useWorkspaceSources` 的实际调用序列驱动：`list(50)`、每次 16 项的 `recognize` 直到 `remaining == 0`、按游标“显示更多”、刷新即重新 `list`、展开即带 `parent_entry_id` 的 `list`。
- **新路径**：`ApplicationBrowser` 的原生入口（`Gesture`/`Observe`/`Advance`/`Ack`/`Reset`），用生产泵 `start()`；测试 sink 的行为与 WebView 端口一致：应用 Complete/分段快照与 Patch 之后才 ACK，处理 ResetRequired/Aborted。展开用 `{kind:"entry"}` 手势，刷新用 `existingObservation` + `explicitRetry` 手势，翻页用 `Advance next`。
- **识别器**：两条路径用同一个测试识别器，形状与 Parquet 声明一致（`.parquet` 扩展名加首尾 `PAR1`），旧路径按相对路径打开，新路径按 held candidate 打开并像目录识别那样再打开一次。真实目录需要已描述的 Worker，这里不使用。
- **进程隔离**：每个队列（模式 × 规模 × 场景）在一个新的子进程里运行（本测试可执行文件的 `wpp_child`），所以进程 CPU、唤醒、物理占用峰值与（feature 下）Rust 堆峰值只属于该模式。S3 假服务在父进程，HTTP 请求按子进程报告的步骤时间窗归属。
- **重复**：对照类测量每格 5 次（调整后复测 3 次），交替先后顺序；表中给中位数与范围。
- **代码**：`crates/prisena-core/src/workspace_browser/application/migration_tests/wpp/`（`compare.rs`、`reach.rs`、`idle.rs`、`fsevents.rs`、`s3_fake.rs`、`client.rs`、`usage.rs`）与 `driver/s3/tests/wp9/wpp_core.rs`；均为 `#[ignore]`，不新增依赖。进程资源用 libSystem 的 `getrusage(2)` 与 `proc_pid_rusage(3)`（`RUSAGE_INFO_V4`）。

### 2.2 Local

- fixture：`target/wpp-checks/fixtures.noindex/local-N/items/` 下 N = 1,000 / 100,000 / 1,000,000 个真实目录项（按每 10,000 个一组硬链接到种子文件，内容 `PAR1PAR1`）。目录名带 `.noindex`，避免 Spotlight 索引百万文件名。fixture 创建不在计时内；目录读取为热缓存。
- 首屏：从构造 Root/服务起，到前 50 行可见（新路径为 sink 应用含 50 行的事件）。
- 内存上界：子进程生命周期内的物理占用峰值（`ri_lifetime_max_phys_footprint`，即“活动监视器”口径）、最大 RSS，以及 feature 下的 Rust 堆峰值（计数分配器，不含 CoreServices/libc 分配）。

### 2.3 S3

仓库里没有 MinIO 或其他 S3 兼容服务端测试，因此用 Driver 层的合成 fake：`s3_fake.rs` 是一个 keep-alive 的 loopback ListObjectsV2 服务，按请求生成页（`continuation-token`、`start-after`、`delimiter=/`、`encoding-type=url` 回显），根前缀含一个 `dir/` CommonPrefix 与 N 个 `item-NNNNNNN.parquet`。应用层走 `access()` 夹具的 Custom 端点（S3 兼容、匿名、HTTP），即新路径的 `S3Compatible` 分支。WP9 的窗口刷新缩放另在核心层测（`wpp_core.rs`，合成的 AWS 通用桶声明，生产 Slice）。

### 2.4 FSEvents

`fsevents.rs`：真实 fseventsd、真实 Local Driver 与应用泵。等视图进入“已跟踪”（Observed 且无轮询原因、`watching()` 为真）后，每个探针创建一个唯一命名的文件，计时从 `write` 开始到 sink 已应用含该名字的事件（小目录读窗口；4k 目录读核心驻留投影，因为新名字可能不在首个窗口）。持续写入负载由**独立的写入进程**产生：`modify` 在被观察目录内以 200 次/秒改写 20 个文件；`subtree` 在未观察的子目录 `busy/` 内以 1,000 次/秒交替创建与删除。没有逐次 flush。

### 2.5 空闲

`idle.rs`：首屏、识别与首个 Pass 结束（Local 另需已跟踪）后静置 3 s，再测 60 s 空闲窗口内的进程 CPU、中断唤醒（`ri_interrupt_wkups`）、macOS 报告的上下文切换，以及（feature）Local 目录调用数与 S3 请求数。基线是只有 tokio 运行时的空进程。

### 2.6 可达范围与排序

`reach.rs`：两条路径都以 500 行（UI 上限）为一页/一窗，反复“显示更多”直到不再提供；统计到达的不同名字数、是否到达末尾、窗口内与跨窗口是否按字节序排列、目录行出现的位置。新路径另记录最终的 traversal/progress/relocation 与驻留行的计费字节。Local 另测原始 `getattrlistbulk` 全遍历（Driver 自己的 32 KiB 流，不保留行）作为完整列举的 I/O 下限。

### 2.7 SFTP/FTPS

用仓库的容器 harness 驱动正式 Driver：SFTP 为 `spikes/storage-browser-sftp/run.sh --driver --only list`（本 WP 加了 `SB_LIST_NETEM_MS`、`SB_LIST_DIRS`、`SB_LIST_READAHEADS`、`SB_LIST_WALL_SECONDS`），netem 加在服务端容器出口；FTPS 用 `harness/run.py up` 起服务端，再以 `container_perf_pass` 逐次运行，延迟由共享该容器网络命名空间、带 `NET_ADMIN` 的 sidecar（SFTP harness 镜像里的 `tc`）注入（`target/wpp-checks/ftp-rtt.sh`）。

### 2.8 不在 Host 内测量的部分

本文所有“可见”都止于 Host 内的 sink 应用事件。之后还有：serde 序列化（已计入，sink 收到的就是原始 `BrowserEvent`）、Tauri Channel IPC、WebView 端 reducer 与虚拟列表渲染。事件体积记录在原始数据中（例如 Local 50 行快照约 3 KB/事件，一个对照场景合计约 0.45 MB），可据此估计 IPC 成本；WebView 渲染须在原生验收中用 Instruments/Web Inspector 另测，Browser Mock 不能代替。

## 3. 原始数据

全部在本 worktree 的 `target/wpp-checks/`（不提交）：

| 内容 | 位置 |
| --- | --- |
| 每次运行的 JSON 行（含 meta：profile、feature、负载） | `raw/{compare-local,compare-s3,reach,idle,fsevents}-<profile>-<UTC>.jsonl` |
| 调整前（识别 16 次/秒）的对照 | `raw/compare-local-release-20261031T165246Z.jsonl`、`runs-before/` |
| 调整后（256 次/秒）的对照 | `raw/compare-local-release-20261031T170249Z.jsonl`、`raw/compare-s3-release-20261031T170140Z.jsonl` |
| 批次日志与负载 | `runs/*.log`、`runs/load.log`、`runs-before/load.log` |
| S3 核心层可达量与缩放 | `runs/s3-core-*.log`（`WPP_S3_CORE_*` 行） |
| SFTP/FTPS | `sftp-rtt/`、`ftp-rtt/` |

复现命令见第 10 节。

## 4. 结果：Local

### 4.1 首屏与常见操作（release，调整后，3 次）

“首屏”含冷启动 Root 构造；“识别”为首屏 50 行全部得到识别结果（Open 之前的识别）；“翻页”为“显示更多”一个 50 行窗口（12 次的中位数与 p95）；“刷新”为显式刷新到新 Pass 结束；“展开”为从展开手势到子目录 50 行可见。中位数（最小–最大），单位 ms。

| 目录项 | 路径 | 首屏 | 识别 50 行 | 翻页 | 刷新 | 展开 |
| --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 | 1.47（1.31–1.48） | 2.40（2.33–2.50） | 0.07（p95 0.44） | 0.56（0.45–0.62） | 0.52（0.43–0.54） |
| 1,000 | 新 | 5.72（5.58–6.02） | 266（258–337） | 2.92（p95 5.91） | 16.3（14.4–27.7） | 6.01（5.97–8.07） |
| 100,000 | 旧 | 1.54（1.37–3.29） | 2.58（2.45–6.20） | 0.13（p95 0.59） | 0.53（0.39–0.76） | 0.41（0.40–0.45） |
| 100,000 | 新 | 5.36（4.00–9.09） | 480（463–500） | 3.09（p95 3.88） | **不执行**（见 6.3） | 6.22（5.71–9.67） |
| 1,000,000 | 旧 | 1.95（1.54–2.27） | 2.93（2.71–449） | 0.08（p95 0.83） | 0.99（0.89–1.03） | 0.88（0.76–1.12） |
| 1,000,000 | 新 | 6.99（6.47–7.63） | 700（472–803） | 3.09（p95 4.40） | **不执行**（见 6.3） | 5.83（5.41–6.48） |

- 新路径首屏比旧路径慢约 4–5 ms，翻页与展开约 3–6 ms，都在一帧（16 ms）以内；首屏与目录规模无关（读取前若干 `getattrlistbulk` 批即发布）。
- 新路径首个有界 Pass（1M/100k 停在 10,000 项扫描上限）在首屏后 0.42–0.74 s 内完成，与识别并发；1k 目录 8 ms。
- 调整前（识别 16 次/秒，5 次）：识别 50 行为 **4.34 s**（1k）、**3.29 s**（100k）、**3.20 s**（1M），旧路径 2–4 ms；首屏、翻页、展开与调整后一致（见原始数据 `compare-local-release-20261031T165246Z.jsonl`）。

### 4.2 内存上界（1M 目录）

子进程整个生命周期的峰值（含首屏、识别、扫描到上限、12 次翻页与刷新），中位数：

| 目录项 | 路径 | 物理占用峰值 | 最大 RSS | Rust 堆峰值 | 新路径计费预留峰值 |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 / 新 | 3.9 / 5.8 MB | 10.6 / 15.3 MB | 0.39 / 1.18 MB | 59.0 MB |
| 100,000 | 旧 / 新 | 3.9 / 14.1 MB | 10.7 / 23.6 MB | 0.39 / 6.72 MB | 74.9 MB |
| 1,000,000 | 旧 / 新 | 3.9 / 14.0 MB | 10.6 / 23.5 MB | 0.39 / 6.72 MB | 74.9 MB |

新路径的内存与 N 无关：100k 与 1M 相同，因为扫描上限 10,000 项、驻留上限 20,000 行先于 N 生效。计费预留是策略信封（调度器的保留上限），不是实际堆；实际 Rust 堆峰值 6.7 MB，物理占用 14 MB。旧路径懒读（只读到当前页），所以更小。

### 4.3 本地调用量（feature 计数，1M，单个对照场景）

| 路径 | 目录打开 | 批读调用 | 读到的项 | stat | 卷查询 |
| --- | --- | --- | --- | --- | --- |
| 旧 | 60 | 702（`ReadDir::next`） | 702 | 23 | 2 |
| 新 | 23,984 | 37（`getattrlistbulk`） | 10,000 | 4,061 | 1,086 |

新路径的目录打开主要来自识别：每个被识别的行重新从 Root 逐级打开父目录并校验身份（`RootHandle::observed_candidate`、`HeldCandidate::open`，外加目录识别式的再打开与应用层的再次打开），约 30 次打开/行；扫描本身只有 37 次批读。本地 SSD 上这是微秒级成本，但在网络卷上每次打开是一次往返（见 6.5）。

## 5. 结果：S3（loopback，S3 兼容端点）

### 5.1 首屏与常见操作（release，调整后，5 次）

| 键数 | 路径 | 首屏 | 识别 50 行 | 翻页 | 刷新 | 展开 | 请求：首屏/识别期间/翻页/刷新/展开 | 合计 | 物理占用峰值 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 | 128（122–203） | 0.04 | 0.20（p95 0.24） | 0.3 | 0.3 | 1 / 0 / 12 / 1 / 1 | 14 | 9.3 MB |
| 1,000 | 新 | 230（227–232） | 11.2（9.0–11.9） | 2.00（p95 2.07） | 12.1 | 12.8 | 1 / 2 / 0 / 3 / 2 | 6 | 10.9 MB |
| 100,000 | 旧 | 162（124–282） | 0.04 | 0.24（p95 0.75） | 0.4 | 0.4 | 1 / 0 / 12 / 1 / 1 | 14 | 9.8 MB |
| 100,000 | 新 | 194（128–351） | 161（55–561） | 2.85（p95 5.20） | 11 次 LIST，未结束* | 28.2（11.8–80.4） | 1 / 10 / 0 / 11 / 3 | 22 | 21.4 MB |
| 1,000,000 | 旧 | 195（162–236） | 0.09 | 0.41（p95 1.44） | 0.8 | 0.7 | 1 / 0 / 12 / 1 / 1 | 14 | 9.6 MB |
| 1,000,000 | 新 | 170（168–200） | 363（212–509） | 3.80（p95 7.96） | 11 次 LIST，未结束* | 24.7（17.1–58.4） | 1 / 10 / 0 / 11 / 3 | 22 | 21.3 MB |

\* 100k/1M 时新路径的前向 Pass 停在 5,500 项（11 个 500 项页）、Partial(Entries)、`restartRequired: false`，Pass 保持打开以便续列；显式刷新从头重列这 5,500 项（11 次 LIST），之后同样停在可续的 Partial。以“新 Pass 结束”为口径的刷新耗时因此不适用，这里给出请求数。

- 首屏两条路径都被冷构造 HTTP 客户端主导（加载系统根证书约 110 ms）。新路径首屏呈双峰：约 125 ms 或约 225 ms，后者恰好多一个 100 ms 泵兜底周期，是唤醒竞态（6.2），本分支已修复，修复后复测见 5.3。
- 翻页：旧路径每次“显示更多”一次 50 键 LIST；新路径在已取回的 500 项原生页内不发请求，跨页时一次 500 键 LIST。
- 新路径在首屏后自动向前预取到 5,500 项（10 次额外 LIST），旧路径不预取。
- 识别（调整前 16 次/秒）：1k 为 2.85–2.96 s；调整后 11 ms。100k/1M 调整后仍为 0.16–0.36 s，因为与前向预取争用 CPU。

### 5.2 每轮请求数与窗口数（WP9 卡片；核心层，生产 Slice）

合成的 AWS 通用桶声明（有序、StartAfter），注入时钟每轮推进 120 s；每个窗口是同一前缀上的一个 50 行 lease。“每轮”为一次配额回合内的后台 LIST 数；“扫完”为所有窗口各完成至少一次校准所需的回合与请求。

| 键数 | 窗口 1 | 2 | 4 | 8 | 16 |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 每轮 1；扫完 1 轮 1 次 | 2；1 轮 2 次 | 3, 3；2 轮 6 次 | 3×3；3 轮 9 次 | 3×6；6 轮 18 次 |
| 100,000 | 同上 | 同上 | 同上 | 同上 | 同上 |
| 1,000,000 | 同上 | 同上 | 同上 | 同上 | 同上 |

- 请求数只随窗口数增长（扫完约等于窗口数，每轮被凭证配额钳在 3 次：每 Binding 每分钟 4 次、保留 1 次给前台），与目录规模（1k/100k/1M）完全无关，满足 WP9 卡片的条件。
- 一轮校准的墙钟时间（loopback，一次 500 项 LIST 加应用）14–22 ms。
- 窗口多于 3 个时，每个窗口的刷新周期被配额拉长：16 个窗口要 6 个配额分钟才轮完一遍。这是 D2/D8 的配额设计，不是性能缺陷，但 UI 不应暗示 30 s 的新鲜度。
- 初始前向 Pass 另有一次性成本：生产 Slice 下首屏后预取 11 个 500 项页（5,500 行，驻留行计费 746 B/行），见 5.1 与第 8 节。

### 5.3 唤醒修复后的复测（3 次）

修复 6.2 之后同一测量（`raw/compare-s3-release-20261031T172337Z.jsonl`）：

| 键数 | 首屏 旧 | 首屏 新 | 识别 50 行 新 | 展开 新 | 翻页 新（中位数） |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 127–157 | 132–158 | 10–14 | 7.0–13.1 | 2.02 |
| 100,000 | 122–140 | 124–139 | 42–69 | 9.8–17.3 | 2.01 |
| 1,000,000 | 121–124 | 123–127 | 54–57 | 9.8–26.6 | 2.02 |

新路径 S3 首屏与旧路径持平（9/9 次不再出现 +100 ms 的峰），识别在前向预取期间也降到 42–57 ms：此前每次识别交接都可能等一个兜底周期。

<!-- WPP-S3-MORE -->

## 6. 发现的缺陷、修复与卡片

### 6.1 已修复：Local 子目录的首次展开停在 ContinuationInvalid（P1，parity 阻断）

- **现象**：新路径里展开任何 Local 子目录，子视图都停在 `paused`（`continuationInvalid`，恢复方式 `rebuildPass`），traversal 为 `Partial(Cancelled, restartRequired)`；该错误码不在自动恢复列表里，只有用户再点一次刷新/重试才能看到内容。旧路径没有这个问题。此前没有测试用真实 Local Driver 展开子目录（核心测试用的 fake Driver 只在 finish 时报告 finding）。
- **定位**：未准备的子目录在 `LocalDriver::source_traits` 里只能给出 `unknown_volume_traits()`；首次 `prepare` 绑定目录后得到真实卷特性，`operation.rs` 在首个 Batch 之前交出 `DriverStep::Capability`。核心在 `browser.rs` 的 `apply_step(Capability)` 采纳新特性、换新的 capability epoch 并 `reconcile.capability_changed()`（清空当前 Pass）；同一个操作随后交来的 Batch 在 `apply_step(Batch)` 找不到 Pass，返回 `ContinuationInvalid`，`poll` 把它记为 pause 并以 Cancelled 停止操作。
- **修复**（`browser.rs` 的 Step 处理）：提交的 Capability 若改变了 lease 的 capability epoch（且不是 Probe），立即以 Cancelled 停止该操作，并把同一用途记入 `deferred`；操作结束后 `poll` 在新 epoch 下排一个新的 Pass。这与 ADR-0238 的规则一致：旧 Pass 退役，新证据只来自采纳后的 epoch，旧证据不被重新标注。
- **测试**：`driver::local::tests::core_first_child_observation_restarts_after_adopted_finding`（真实 Local Driver + 核心，展开 `child/` 后得到 3 行且 `CompletedTraversal`）；修复前失败、修复后通过。修复后新路径展开 1k/100k/1M 子目录为 5.8–6.2 ms（4.1 节）。

### 6.2 已修复：运行器消息先唤醒、后入队，泵退回 100 ms 兜底计时器

- **现象**：S3 新路径首屏呈双峰，约 125 ms 或约 225 ms（1k 键调整后 5 次中 5 次为 227–232 ms），多出的恰好是泵的 100 ms 兜底间隔（`foreground_direct.max_wait`）。
- **定位**：`application/wake.rs` 的 `WakeDriver` 在 Driver 的 `prepare`/`next`/`finish` 返回时就 `notify_one()`，而 `settle.rs` 的运行器在此之后才把 `Ready`/`Step`/`Finished` 写入通道。泵若在两者之间完成一轮，就看不到消息，也不会再被唤醒，只能等兜底计时器。任何交接都可能命中；S3 首屏因为准备阶段较长而最明显。
- **修复**：`Launch` 增加 `wake`，运行器在每条消息（Ready、Step、Paused、Finished、PreparationFailed）入队之后再通知；`StorageBrowser::set_wake` 由应用层在 Local、S3、SFTP、FTPS 四处安装时设置。`WakeDriver` 的提前通知保留（多一次空转无害）。Mounted Root Check 自己等待通道，不需要泵。
- **测试**：`core_tests::runner_messages_wake_the_pump_only_after_enqueue`：只在收到通知时 `poll` 的泵（没有兜底计时器）必须仅靠唤醒完成首个观察。修复后复测见 5.3。

### 6.3 已按测量调整：后台识别速率 16 → 256 次/秒（D8）

- **现象**：新路径识别首屏 50 行需 3.2–4.3 s（Local）、2.9 s（S3），旧路径 2–4 ms；500 行窗口约 31 s。原因是 `background_recognition: fairness(1, 30_000, 16)` 每秒只放行 16 个候选（`browser/recognition.rs` 的 `admit_rate`）。
- **调整**：`policy.rs` 改为 256 次/秒（仍是 1 个 permit 串行）。调整后识别 50 行：Local 266 ms（1k）/480 ms（100k）/700 ms（1M），S3 11 ms（1k）。R5 回归测试改为用多于速率上限的候选（`cap + 10` 个），仍断言一个间隔内放行不超过上限、下一个间隔恢复放行。
- **剩余差距**（卡片 C3）：每个候选一个泵回合、一个 blocking 任务、一次 Patch 与一次 ACK，约 5 ms/行；与首个 Pass 并发时更慢。批量识别与合并 Patch 才能接近旧路径的毫秒级。

### 6.4 卡片（交协调者；需要设计裁决或较大改动）

| 卡片 | 优先级 | 问题与数据 | 代码位置 | 建议 |
| --- | --- | --- | --- | --- |
| **C1** 超过扫描上限的 Local 目录里，显式刷新被拒绝 | P1（parity） | 100k/1M 目录首个 Pass 到 10,000 项上限后为 `coverageLimited`；用户刷新得到 `paused`（`limit`，恢复 `awaitCapacityOrScopeChange`），10 s 内没有新 Pass（5 次/5 次）。旧路径刷新 0.5–1.0 ms。同一闸门也让该目录在 10 分钟内没有周期校准 | `reconcile.rs` `can_restart`（`CoverageLimited => requalify && now >= requalification_at`），`browser.rs` `queue` 返回 `RepeatedNoProgress`；`limited_scope_requalification_interval = 600 s` | 显式 `ExplicitRetry` 手势（ForegroundDirect）不受 `requalification_at` 限制，仍受前台速率与 Slice 约束；自动校准保留 600 s。需要核心行为裁决，非 wire 变更 |
| **C2** S3 兼容端点的页内顺序 | P2（可见差异） | 每个 500 项原生页里 CommonPrefixes 排在 Contents 之后，`dir/` 显示在第 499 行（旧路径第 0 行，旧路径每页按名字排序）。AWS 通用桶在核心里按字节序合并，不受影响 | `driver/s3/mod.rs` `validate_page` 的兼容分支保留服务端顺序；`directory_buckets_are_not_qualified_and_compatible_order_is_unknown` 断言了这一点 | 兼容端点在一页之内按原始键字节合并 Contents 与 CommonPrefixes（只是呈现，比较器仍为 `NoGlobalOrder`），或由 Explorer 把目录行放在页首；需 owner 裁决“顺序声明”与“呈现”的界线 |
| **C3** 识别吞吐与 I/O 放大 | P2 | 调整速率后，Local 识别 50 行仍需 250–600 ms（5–12 ms/行；500 行窗口约 2.5–6 s）；每行约 30 次目录打开（旧路径 1 次）。网络卷上每次打开是一次往返 | `application/recognition.rs` `recognize_next`（每个泵回合 1 个候选、1 个 blocking 任务、1 次 Patch/ACK），`root_handle.rs` `observed_candidate`/`HeldCandidate::open` 逐级从 Root 重开 | 同一父目录下的候选成批识别（一个 blocking 任务、复用已持有的父目录描述符），一批一个 Patch |
| **C4** 空闲成本 | P1（能耗） | 见 7.2：空闲 60 s 内 Local 1k 目录 2.2 s CPU/分钟、约 29 次中断唤醒/秒、12.8 万次目录打开/分钟；S3 仅泵本身 0.2 s CPU/分钟、约 29 次唤醒/秒；旧路径约 0 | `application.rs` `start()` 的 100 ms 兜底计时器（每回合还 spawn 一次 `recognize_next`）；`browser.rs` `schedule_next` 对已跟踪的 Local 视图仍按 5/15/60 s 校准；`projection.rs` 重新观察同一行时新建 `BrowserEntry` 且 `recognition: Unknown`，每次校准都触发重新识别（Explorer 的格式标记会闪烁） | (a) 核心给出最近的截止时间，泵睡到那时（或无工作时退避到 ≥1 s）；(b) FSEvents 正在跟踪时 Local 校准改为慢速兜底（建议 60/300/600 s，轮询模式保留 5/15/60 s），需代码区分跟踪状态；(c) 原生项未变（身份、大小、mtime、类型相同）时保留识别结果，需对 EntryWitness 键语义作裁决 |
| **C5** S3 显式刷新与预取的请求量 | P2 | 大前缀首屏后预取 10 个额外 500 项页；显式刷新从头重列 5,500 项（11 次 LIST），旧路径刷新 1 次 50 键 LIST。一个对照场景新路径 22 次请求、旧路径 14 次 | `browser.rs` `observe` 对显式刷新排 `InitialEnumeration`（`deferred_refresh` 对 S3 显式刷新也是如此）；首个 Slice 被 S3 Driver 按整片预付（`driver/s3/mod.rs` 的 `reservation`，`retained_bytes` 32 MiB）收窄到 11 页 = 5,500 项，runner 不等 UI 推进就取完这 11 页 | 显式刷新只重列可见窗口（与 WP9 窗口校准同一机制），前向 Pass 在用户推进时再续；预取页数作为 D8 值（建议 2 页） |

<!-- WPP-CARDS -->

## 8. 大目录的可达范围与排序：新旧对照（WP13 输入）

方法见 2.6：两条路径都以 500 行为一页/一窗反复“显示更多”，直到不再提供下一页。旧路径为 `PRISENA_STORAGE_BROWSER` 未设置时的 RootSource；新路径为 `ApplicationBrowser`。原始数据：`raw/reach-release-*.jsonl`。

### 8.1 结果

| 来源 | 目录项 | 路径 | 最远到达 | 到达末尾 | 显示顺序 | 结束状态 | 耗时* |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Local | 100,000 | 旧 | 5,000（`truncated`） | 否 | 未排序（APFS 哈希序） | 无游标 | 9 ms |
| Local | 100,000 | 新 | 10,000 | 否 | 未排序（同一哈希序） | `Partial(Entries)`、`coverageLimited`、`relocation: retainedOnly`、不再提供 Next | 3.8 s |
| Local | 1,000,000 | 旧 | 5,000（`truncated`） | 否 | 未排序 | 无游标 | 16 ms |
| Local | 1,000,000 | 新 | 10,000 | 否 | 未排序 | 同上 | 3.9 s |
| S3 | 100,000 | 旧 | 20,000（Root 缓存上限，`truncated`） | 否 | 已排序（每页按名字排序，页是字典序区间） | 无游标 | 28 ms，40 次 LIST |
| S3 | 100,000 | 新 | **100,001（全部）** | **是**（`completedTraversal`） | 跨窗口有序；首个 500 项页内 `dir/` 排在 499 个对象之后 | 驻留始终 20,000 行，`retainedOnly` | 45.6 s，201 次 LIST |
| S3 | 1,000,000 | 旧 | 20,000 | 否 | 已排序 | 无游标 | 29 ms，40 次 LIST |
| S3 | 1,000,000 | 新 | <!-- S3-1M-REACH --> | | | | |

\* 耗时含测试 sink 对每个事件做 JSON 计量的开销，只用于比较量级；新路径每“显示更多”一次（500 行）在 S3 上是一次 LIST。

### 8.2 WP13 需要的四个数据点

1. **S3 在生产策略下的前向可达量**：首屏后不推进 UI 时，前向 Pass 自动预取到 5,500 项（11 个 500 项页；S3 Driver 按 32 MiB `retained_bytes` 为整个 Slice 预付，把 Slice 收窄到 11 页）后停在可续的 `Partial(Entries)`；应用层（S3 兼容）与核心层（合成 AWS 通用桶、生产 Slice 4,096 请求）一致，均为 11 次 LIST、5,500 驻留行。随 UI 推进可以一直走到末尾（100k：201 次 LIST），驻留行被回收、始终不超过 20,000；回看只限驻留范围（`retainedOnly`）。WP13 调研推断的“约 20,000 项”是驻留上限，不是可达上限。
2. **Local 1M 全遍历的耗时与内存**：Driver 自己的 `getattrlistbulk` 流读完 1,000,000 项需 5.6 s（100,000 项 0.14 s），不保留行时物理占用 3.3 MB。新路径停在 10,000 项扫描上限；若全部驻留，按计费 762 B/行约 0.76 GB，按实测 Rust 堆约 0.75 KB/行（10,000 行 7.9 MB）同样约 0.75 GB，所以完整的大目录浏览需要 WP13 的有界磁盘索引，而不是放宽驻留上限。
3. **SFTP/FTPS 在 25、50、100 ms RTT 下的 1M 遍历**：见第 9 节。
4. **每个驻留行的字节数**：核心计费（`Projection::bytes()`/行数）Local 762 B/行，S3 746 B/行（核心层）至 831 B/行（应用层，含 ETag）；实测 Rust 堆峰值折算 Local 约 0.79 KB/行，S3 约 1.1 KB/行（含解析缓冲与预取中的页）。D8 的驻留预算 32 MiB / 20,000 行合 1,678 B/行，相对实测约 2 倍余量。

### 8.3 逐个来源的判断

| 来源 | 新路径相对旧路径 | 对“切换默认”的影响 |
| --- | --- | --- |
| Local | **不倒退**：可达范围 5,000 → 10,000；两者都不能到达末尾、都按 APFS 哈希序显示、都不排序。新路径对超出上限明确显示 `coverageLimited`，旧路径只给 `truncated`。缺陷：超过上限的目录里显式刷新被拒绝（卡片 C1） | 可达性不阻断切换；C1 须先修 |
| S3 通用桶/兼容端点 | **可达性改善**：旧路径止于 20,000，新路径可逐窗口到达末尾；内存不随推进增长（驻留 20,000 行）。**顺序部分倒退**：兼容端点每个 500 项页内 CommonPrefixes 排在 Contents 之后（旧路径每页排序）；AWS 通用桶在核心里按字节序合并，不受影响（卡片 C2） | C2 是可见的顺序差异，建议切换前处理或明确接受 |
| HDFS | 旧路径没有 HDFS 浏览；新路径按 HDFS 契约 5,000 项（未接入应用，未测） | 不涉及 |
| SFTP/FTPS | 旧路径只读不可浏览；新路径见第 9 节 | 不涉及 Local/S3 的切换 |

<!-- WPP-REACH-MORE -->

<!-- WPP-RESULTS -->
