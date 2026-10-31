# 通用存储浏览器：默认切换前的性能与 parity 证据（WP-P）

日期：2026-10-31 至 2026-11-01。

**状态**：测试环境的性能证据与 parity 对照，**不是原生应用验收**，也不授权切换默认路径。所有时延都在 Host 进程内测到“核心已发布、测试 sink 已应用”为止；Tauri Channel 传输与 WebView 渲染不在其中（第 2.8 节）。D8 数值已于 2026-10-31 由 owner 授权委托采纳，可由测量修正；本文给出依据测量的修正建议与已做的调整。

- 计划与卡片：[执行计划](storage-browser-execution-plan-20261029.md) §2（D8）、WP8/WP9 卡片、§9（双轨开关）；map [#912](https://github.com/prisena/prisena/issues/912)。
- 数值来源：[ADR-0238 D8](../decisions/0238-revise-storage-browser-contract-v2.md)、`crates/prisena-core/src/workspace_browser/policy.rs`、[ARCHITECTURE](../ARCHITECTURE.md) 的 Storage Browser 各子节、[SFTP](../SFTP_CONNECTIONS.md) 与 [FTPS](../FTPS_CONNECTIONS.md) 连接指南。
- 代码基线：main `893bc680`（WP11b 合并后）加本分支 `sb/wpp-performance`。

## 摘要

**测了什么**：Local 1k/100k/1M 与 S3（loopback 兼容端点）的新旧对照（首屏、Open 前识别、翻页、刷新、展开、内存、调用与请求数）；WP9 窗口刷新的请求缩放（核心层）；FSEvents 事件到核心发布的时延（含两种持续写入负载）；空闲 60 s 的 CPU 与唤醒；Local/S3 100k/1M 的可达范围与排序；SFTP 1M、FTPS 100k/1M 在 0/25/50/100 ms 注入 RTT 下的 Driver 遍历。

**主要数字**（中位数或范围，详见各节）：

| 项 | 旧路径 | 新路径 |
| --- | --- | --- |
| Local 首屏（1k/100k/1M） | 1.5–2.0 ms | 5.4–7.0 ms |
| Local 翻页 / 展开 | 0.1 / 0.4–0.9 ms | 2.9–3.1 / 5.8–6.2 ms（展开在 6.1 修复后） |
| Local 1M 内存（物理占用峰值） | 3.9 MB | 14 MB（100k 与 1M 相同） |
| 识别首屏 50 行（Open 前） | 2–3 ms | Local 0.27–0.70 s、S3 10–69 ms（调整前 2.9–4.3 s） |
| S3 首屏（唤醒修复后） | 121–157 ms | 123–158 ms |
| WP9 每轮请求 | — | min(窗口数, 3)，与 1k/100k/1M 无关 |
| FSEvents p95（目标 < 1 s） | 无实时更新 | 40 项 37 ms；200 次/秒改写 51 ms；4,000 项 163–239 ms；子目录 1,000 次/秒写入 2 次中 1 次冻结 |
| 空闲 | 约 0 | 约 29 次唤醒/秒、0.2–2.2 s CPU/分钟 |
| 可达范围（1M） | Local 5,000、S3 20,000 | Local 10,000、S3 全部（2,001 次 LIST，驻留恒为 20,000 行） |
| SFTP 1M 全遍历（预读 4） | — | 3.6 / 80.2 / 141.0 / 269.1 s（0/25/50/100 ms），约 29 MB |
| FTPS 1M 全遍历 | — | Pure-FTPd 2.1 / 3.1 / 4.2 / 7.4 s；ProFTPD 30.5–34.4 s（服务端限速）；约 12.6 MB |

**缺陷与调整**：修复两个代码缺陷——Local 子目录首次展开停在 `ContinuationInvalid`（6.1）、运行器先唤醒后入队使泵退回 100 ms 兜底（6.2，S3 首屏偶发 +100 ms）；按测量调整两个 D8 值——`background_recognition` 16 → 256 次/秒（6.3）、`background_calibration` 32 → 512 次/秒（6.4，同时修复 Local 实时视图冻结）。另有七张卡片 C1–C7（6.5）。

**对切换的判断**（第 12 节）：性能本身不再阻断切换；切换前须处理或明确接受 C1（超过扫描上限的 Local 目录刷新被拒）、C6（高频写入下实时视图冻结）、C4（空闲能耗）与 C2（S3 兼容端点页内顺序）。WebView 渲染与原生验收不在本文范围内。

## 1. 环境

| 项 | 值 |
| --- | --- |
| 机器 | Apple M2 Max（Mac14,6），12 核，96 GiB |
| OS | macOS 27.0.1（26A434），arm64，APFS（区分大小写：否） |
| 工具链 | rustc 1.98.1（`rust-toolchain.toml`） |
| 构建 profile | 主数据：`cargo test --release`（opt-level 3，无 LTO，codegen-units 16）。`storage-browser-measurements` feature 打开计数分配器与 Local 调用计数，只用于对照类测量；FSEvents 时延用不带该 feature 的 release 构建 |
| 容器 | Docker Desktop 29.3.1（linux/arm64）；SFTP：OpenSSH 10.3p1；FTPS：Pure-FTPd 1.0.54、ProFTPD 1.3.9c |
| 负载 | 机器同时运行其他 Agent 的构建；每批次前后的 `uptime`、`pgrep -x cargo/rustc` 与 mds/fseventsd CPU 记录在 `target/wpp-checks/runs*/load.log`。测量期间 load average 约 2–7；Spotlight 的 `mds` 全程约占 1 个核心（与本测量无关的索引）。新旧两种模式在同一批次里交替顺序运行，比较是同负载下的相对值 |

各批次的负载（`uptime` 的 1/5/15 分钟 load average，批次开始与结束各记一次）：

| 批次 | 内容 | load average | 备注 |
| --- | --- | --- | --- |
| 1（`runs-before/`，00:50–00:55） | 调整前 Local 对照 5 次、S3 对照（部分） | 3.3–3.6 | 低负载 |
| 2（`runs/`，00:57–01:18） | 识别调整后 S3/Local 对照、可达范围（失败后重测）、S3 核心层、空闲 | 5–84 | 其他 Agent 大量构建，01:01 时 1 分钟负载 83.9；本文只采用其中与负载无关的计数（请求数、可达量、空闲进程自身的 CPU 与唤醒）和 S3 空闲 |
| 3（`runs3/`，01:21–01:40） | 唤醒修复后 S3/Local 对照、可达范围、Local 空闲（含/不含识别） | 3.2–10.9 | 主要数据 |
| FSEvents（`runs-fsevents3/`，06:12–06:20） | 校准速率调整后的全部场景 2 次 | 2.3–3.6 | 结束时 fseventsd 因写入负载约 2 个核心 |
| SFTP（`sftp-rtt/`，06:22–06:35） | 1M、预读 4/8、0/25/50/100 ms | 2.0–7.6 | 时延由注入的 RTT 主导 |
| FTPS（`ftp-rtt/`，06:36–06:40） | 100k/1M、Pure-FTPd/ProFTPD、0/25/50/100 ms | 4.6–5.5 | 时延由 RTT 与服务端主导 |

测量期间没有其他 Agent 在本 worktree 构建；`pgrep -x cargo/rustc` 记录了其他 worktree 的构建进程数。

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

复现命令见第 13 节。

## 4. 结果：Local

### 4.1 首屏与常见操作（release，调整后，3 次）

“首屏”含冷启动 Root 构造；“识别”为首屏 50 行全部得到识别结果（Open 之前的识别）；“翻页”为“显示更多”一个 50 行窗口（12 次的中位数与 p95）；“刷新”为显式刷新到新 Pass 结束；“展开”为从展开手势到子目录 50 行可见。中位数（最小–最大），单位 ms。

| 目录项 | 路径 | 首屏 | 识别 50 行 | 翻页 | 刷新 | 展开 |
| --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 | 1.47（1.31–1.48） | 2.40（2.33–2.50） | 0.07（p95 0.44） | 0.56（0.45–0.62） | 0.52（0.43–0.54） |
| 1,000 | 新 | 5.72（5.58–6.02） | 266（258–337） | 2.92（p95 5.91） | 16.3（14.4–27.7） | 6.01（5.97–8.07） |
| 100,000 | 旧 | 1.54（1.37–3.29） | 2.58（2.45–6.20） | 0.13（p95 0.59） | 0.53（0.39–0.76） | 0.41（0.40–0.45） |
| 100,000 | 新 | 5.36（4.00–9.09） | 480（463–500） | 3.09（p95 3.88） | **被拒绝**（C1） | 6.22（5.71–9.67） |
| 1,000,000 | 旧 | 1.95（1.54–2.27） | 2.93（2.71–449） | 0.08（p95 0.83） | 0.99（0.89–1.03） | 0.88（0.76–1.12） |
| 1,000,000 | 新 | 6.99（6.47–7.63） | 700（472–803） | 3.09（p95 4.40） | **被拒绝**（C1） | 5.83（5.41–6.48） |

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

### 5.1 首屏与常见操作（release，识别调整后、唤醒修复前，5 次；批次 2，高负载）

| 键数 | 路径 | 首屏 | 识别 50 行 | 翻页 | 刷新 | 展开 | 请求：首屏/识别期间/翻页/刷新/展开 | 合计 | 物理占用峰值 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 | 128（122–203） | 0.04 | 0.20（p95 0.24） | 0.3 | 0.3 | 1 / 0 / 12 / 1 / 1 | 14 | 9.3 MB |
| 1,000 | 新 | 230（227–232） | 11.2（9.0–11.9） | 2.00（p95 2.07） | 12.1 | 12.8 | 1 / 2 / 0 / 3 / 2 | 6 | 10.9 MB |
| 100,000 | 旧 | 162（124–282） | 0.04 | 0.24（p95 0.75） | 0.4 | 0.4 | 1 / 0 / 12 / 1 / 1 | 14 | 9.8 MB |
| 100,000 | 新 | 194（128–351） | 161（55–561） | 2.85（p95 5.20） | 11 次 LIST，未结束* | 28.2（11.8–80.4） | 1 / 10 / 0 / 11 / 3 | 22 | 21.4 MB |
| 1,000,000 | 旧 | 195（162–236） | 0.09 | 0.41（p95 1.44） | 0.8 | 0.7 | 1 / 0 / 12 / 1 / 1 | 14 | 9.6 MB |
| 1,000,000 | 新 | 170（168–200） | 363（212–509） | 3.80（p95 7.96） | 11 次 LIST，未结束* | 24.7（17.1–58.4） | 1 / 10 / 0 / 11 / 3 | 22 | 21.3 MB |

\* 100k/1M 时新路径的前向 Pass 停在 5,500 项（11 个 500 项页）、Partial(Entries)、`restartRequired: false`，Pass 保持打开以便续列；显式刷新从头重列这 5,500 项（11 次 LIST），之后同样停在可续的 Partial。以“新 Pass 结束”为口径的刷新耗时因此不适用，这里给出请求数。

- 首屏两条路径都被冷构造 HTTP 客户端主导（加载系统根证书约 110 ms）。新路径首屏呈双峰：约 125 ms 或约 225 ms，后者恰好多一个 100 ms 泵兜底周期，是唤醒竞态（6.2）。低负载的批次 1 同样出现（1k 键 5 次中 3 次为 226–237 ms，2 次为 125–126 ms），所以不是负载造成的。本分支已修复，低负载下的修复后复测见 5.3。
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

新路径 S3 首屏与旧路径持平（9/9 次不再出现 +100 ms 的峰），识别在前向预取期间也降到 42–69 ms：此前每次识别交接都可能等一个兜底周期。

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

### 6.4 已按测量调整：后台校准速率 32 → 512 次/秒（D8），修复 Local 实时视图冻结

- **现象**（只在 release 构建出现，debug 太慢不触发）：4,000 项目录里接连创建文件（间隔 10–59 ms），前 4 个在 97–488 ms 内可见，之后视图停在 `paused`（`limit`，`awaitCapacityOrScopeChange`），后续变化 5 s、乃至 180 s 内都不出现（两次各 36/40 未出现；同时有 200 次/秒改写负载时 40/40 未出现）。小目录（40 项）不受影响。
- **定位**：Local 的脏跟进与周期校准用 `BackgroundCalibration` 类；每次 `getattrlistbulk` 补充都要经 `authority.rs` 的 `admit_request` → `scheduler.admit_rate`（本次测得每次补充 315 项，4,000 项重扫约 13 次请求）。release 下重扫很快，100 ms 一次脏跟进就超过每秒 32 次的类速率，重扫以 `Limit(Requests)` 中断、`restart_required`；`reconcile.rs` 的 `finished_slice` 把“未超过上次峰值的中断重扫”记为无进展，`restart_attempts` 达到 1 就设 `ProgressLimited(RepeatedNoProgress)`，此后 `can_restart` 一律拒绝，视图冻结。
- **调整**：`policy.rs` 把 `background_calibration.requests_per_interval` 改为 512（一个 permit 不变），足以每 100 ms 重扫一次 10,000 项上限的目录。新增守护测试 `driver::local::tests::local_rescans_fit_the_background_calibration_rate`。S3/SFTP/FTPS 的后台工作另受凭证配额与 Slice 约束，速率上调不改变它们每分钟的登录/请求上限。
- **复核**：release 下同一顺序诊断（`wpp_fsevents_sequence_diagnosis`）12/12 可见（22–249 ms），调整前 4/12；场景结果见 7.1。
- **剩余风险**（卡片 C6）：名字很长时一次补充只装几十项，10,000 项重扫需要的请求会超过 512；结构性问题是“速率拒绝/脏重扫中断”被当作无进展而永久冻结，应当在速率区间后重试，而不是进入 `ProgressLimited`。

### 6.5 卡片（交协调者；需要设计裁决或较大改动）

| 卡片 | 优先级 | 问题与数据 | 代码位置 | 建议 |
| --- | --- | --- | --- | --- |
| **C1** 超过扫描上限的 Local 目录里，显式刷新被拒绝 | P1（parity） | 100k/1M 目录首个 Pass 到 10,000 项上限后为 `coverageLimited`；用户刷新得到 `paused`（`limit`，恢复 `awaitCapacityOrScopeChange`），10 s 内没有新 Pass（5 次/5 次）。旧路径刷新 0.5–1.0 ms。同一闸门也让该目录在 10 分钟内没有周期校准 | `reconcile.rs` `can_restart`（`CoverageLimited => requalify && now >= requalification_at`），`browser.rs` `queue` 返回 `RepeatedNoProgress`；`limited_scope_requalification_interval = 600 s` | 显式 `ExplicitRetry` 手势（ForegroundDirect）不受 `requalification_at` 限制，仍受前台速率与 Slice 约束；自动校准保留 600 s。需要核心行为裁决，非 wire 变更 |
| **C2** S3 兼容端点的页内顺序 | P2（可见差异） | 每个 500 项原生页里 CommonPrefixes 排在 Contents 之后，`dir/` 显示在第 499 行（旧路径第 0 行，旧路径每页按名字排序）。AWS 通用桶在核心里按字节序合并，不受影响 | `driver/s3/mod.rs` `validate_page` 的兼容分支保留服务端顺序；`directory_buckets_are_not_qualified_and_compatible_order_is_unknown` 断言了这一点 | 兼容端点在一页之内按原始键字节合并 Contents 与 CommonPrefixes（只是呈现，比较器仍为 `NoGlobalOrder`），或由 Explorer 把目录行放在页首；需 owner 裁决“顺序声明”与“呈现”的界线 |
| **C3** 识别吞吐与 I/O 放大 | P2 | 调整速率后，Local 识别 50 行仍需 250–600 ms（5–12 ms/行；500 行窗口约 2.5–6 s）；每行约 30 次目录打开（旧路径 1 次）。网络卷上每次打开是一次往返 | `application/recognition.rs` `recognize_next`（每个泵回合 1 个候选、1 个 blocking 任务、1 次 Patch/ACK），`root_handle.rs` `observed_candidate`/`HeldCandidate::open` 逐级从 Root 重开 | 同一父目录下的候选成批识别（一个 blocking 任务、复用已持有的父目录描述符），一批一个 Patch |
| **C4** 空闲成本 | P1（能耗） | 见 7.2：空闲 60 s 内 Local 1k 目录 2.2 s CPU/分钟、约 29 次中断唤醒/秒、12.8 万次目录打开/分钟；S3 仅泵本身 0.2 s CPU/分钟、约 29 次唤醒/秒；旧路径约 0 | `application.rs` `start()` 的 100 ms 兜底计时器（每回合还 spawn 一次 `recognize_next`）；`browser.rs` `schedule_next` 对已跟踪的 Local 视图仍按 5/15/60 s 校准；`projection.rs` 重新观察同一行时新建 `BrowserEntry` 且 `recognition: Unknown`，每次校准都触发重新识别（Explorer 的格式标记会闪烁） | (a) 核心给出最近的截止时间，泵睡到那时（或无工作时退避到 ≥1 s）；(b) FSEvents 正在跟踪时 Local 校准改为慢速兜底（建议 60/300/600 s，轮询模式保留 5/15/60 s），需代码区分跟踪状态；(c) 原生项未变（身份、大小、mtime、类型相同）时保留识别结果，需对 EntryWitness 键语义作裁决 |
| **C5** S3 显式刷新与预取的请求量 | P2 | 大前缀首屏后预取 10 个额外 500 项页；显式刷新从头重列 5,500 项（11 次 LIST），旧路径刷新 1 次 50 键 LIST。一个对照场景新路径 22 次请求、旧路径 14 次 | `browser.rs` `observe` 对显式刷新排 `InitialEnumeration`（`deferred_refresh` 对 S3 显式刷新也是如此）；首个 Slice 被 S3 Driver 按整片预付（`driver/s3/mod.rs` 的 `reservation`，`retained_bytes` 32 MiB）收窄到 11 页 = 5,500 项，runner 不等 UI 推进就取完这 11 页 | 显式刷新只重列可见窗口（与 WP9 窗口校准同一机制），前向 Pass 在用户推进时再续；预取页数作为 D8 值（建议 2 页） |
| **C6** 无进展规则误伤脏重扫与速率拒绝 | P1（稳健性） | 6.4 的冻结根因：中断的脏重扫（`pass_progress <= progress_peak`）与速率拒绝（`Limit(Requests)`）都被计为无进展，`restart_attempts` 为 1 即 `ProgressLimited`，之后没有任何自动恢复；超过上限的大目录同样落入 `coverageLimited` 后不再校准（C1）。512 次/秒只消除了常见名字长度下的触发条件 | `reconcile.rs` `finished_slice`、`can_restart`；`policy.rs` `restart_attempts: 1` | 已完成过一次完整遍历的目录，其脏重扫不参与无进展计数，或以新的峰值重新计；速率拒绝按 `rate_interval` 退避重试，不改变 progress |
| **C7** SFTP/FTPS 一个 Slice 的实际可达量低于 D8 推导 | P3（WP13 输入） | `policy.rs` 的注释按“1M/500 = 2,000 批”推导一个 Slice 可覆盖 100 万项。实测 SFTP 一批是一个 READDIR 回复（OpenSSH 每次 100 个名字，1M 为 10,001 批），2,000 批在 20 万项处截断，+100 ms RTT 时 45 s 墙钟在约 16.7 万项处先到；1M 列举的源字节 SFTP 154.5 MB、FTPS 155 MB（Pure-FTPd）/211 MB（ProFTPD），64 MiB 在约 43 万 / 32 万项处截断（第 9 节） | `policy.rs` 通用 `SliceLimits`（`batches: 2000`、`source_bytes: 64 MiB`）；`driver/sftp/operation.rs` 的批不跨 READDIR 回复 | 若要求一个 Slice 覆盖 1M：SFTP 把相邻回复合并成最多 500 项一批（或批数 ≥ 10,001、请求 ≥ 10,007），源字节 ≥ 256 MiB；否则把“一个 Slice 约 20 万（SFTP）/ 32–43 万（FTPS）项”记为实际上界。宜与 WP13 的有界索引一并裁决 |

## 7. 结果：FSEvents 与空闲

### 7.1 FSEvents 事件到核心发布的可见更新

每个场景每次 60 个探针（4k 目录 40 个，20k 目录 10 个），单个探针最多等 5 s，“未见”即 5 s 内没有出现。release、不带计数分配器。

**调整后**（后台校准 512 次/秒、唤醒修复；2 次合并，`raw/fsevents-release-20261031T222053Z.jsonl`）：

| 场景 | 负载（独立写入进程） | n | 中位数 | p95 | 最大 | 未见 |
| --- | --- | --- | --- | --- | --- | --- |
| 40 项，安静 | 无 | 120 | 16 ms | 37 ms | 41 ms | 0 |
| 40 项，目录内改写 | 200 次/秒改写 20 个文件 | 120 | 25 ms | 51 ms | 54 ms | 0 |
| 40 项，子目录高频写 | `busy/` 内 1,000 次/秒创建/删除 | 69 | 26 ms | 50 ms | 58 ms | **51**（第 1 次 0，第 2 次 51） |
| 4,000 项，安静（驻留投影） | 无 | 80 | 141 ms | 239 ms | 264 ms | 0 |
| 4,000 项，目录内改写（驻留投影） | 200 次/秒 | 80 | 98 ms | 163 ms | 174 ms | 0 |
| 20,000 项（超过扫描上限） | 无 | 0 | — | — | — | 20/20 |

**调整前**（后台校准 32 次/秒；`runs-fsevents/fsevents.log`（中止的第 1 批）与 `raw/fsevents-release-20261031T220601Z.jsonl`）：40 项安静 p95 66–68 ms、最大 117–137 ms；40 项目录内改写 p95 336–443 ms、最大 456–556 ms；子目录高频写一次 59/60 未见、另一次 p95 685 ms；4,000 项安静 36/40 未见、改写 40/40 未见（6.4 的冻结）。

- **目标 p95 < 1 s**：调整后在 40 项与 4,000 项目录、安静与 200 次/秒改写负载下都满足（p95 37–239 ms）。时延由 FSEvents 50 ms 合并、100 ms 脏跟进间隔与一次全目录重扫组成；4,000 项目录的 p95 约 0.24 s 主要是重扫。
- **未满足**：子目录 1,000 次/秒持续写入时，2 次中有 1 次视图冻结（51/60 未见），调整前也是 2 次中 1 次（59/60）。冻结后不再恢复，形态与 6.4 相同，判断为 C6 的无进展规则（未单独诊断）。这是“切换默认”前须解决的稳健性问题。
- **代价**：4,000 项目录在 200 次/秒改写下，每个变化都触发一次全目录重扫，测试进程约占一个核心（97–99%）。
- **超过扫描上限**：20,000 项目录里新建的文件不出现，视图也不进入已跟踪状态（`coverageLimited`）；旧路径根本没有实时更新，所以不是倒退，但应在 UI 中说明（与 C1 相关）。
- WebView 渲染不在其中（2.8）：上表止于 Host 内 sink 应用事件；一次 50 行窗口的 Patch 约 1–3 KB JSON。

### 7.2 空闲校准的 CPU 与唤醒（60 s 空闲窗口，release）

| 队列 | CPU（ms/分钟） | 中断唤醒/s | 上下文切换/s | 空闲期间的本地调用 | S3 请求 |
| --- | --- | --- | --- | --- | --- |
| 基线（仅 tokio 运行时） | 0.1 | 0.0 | 0.1 | — | — |
| 旧 Local 1k / 1M | 0.1 / 0.2 | 0.1 / 0.1 | 0.1 / 0.1 | 0 | — |
| 新 Local 1k（含识别） | 1,927–2,222 | 29.1–29.4 | 99–227 | 12,000 项（12 次扫描）、128,532 次目录打开、21,948 次 stat | — |
| 新 Local 1k（不装识别器） | 271 | 29.2 | 48 | 12,000 项、2,532 次目录打开、348 次 stat | — |
| 新 Local 1M（含识别） | 1,092 | 29.0 | 51 | 0（`coverageLimited` 后不再校准） | — |
| 新 Local 1M（不装识别器） | 693 | 29.0 | 47 | 0 | — |
| 旧 S3 100k | 0.9 | 0.1 | 0.4 | — | 0 |
| 新 S3 100k | 196 | 29.2 | 40 | — | 0（测试夹具为手动校准） |

- **泵的底噪**：新路径一旦开始浏览，每个窗口的泵以 100 ms 兜底计时器空转（每回合还 spawn 一次识别任务），约 29 次中断唤醒/秒、0.2–0.3 s CPU/分钟；旧路径空闲时为 0。
- **Local 周期校准**：FSEvents 正在跟踪时，可见目录仍每 5 s 全量重扫一次（1k 目录 12 次/分钟）。
- **校准触发重新识别**：每次重新观察都新建 `BrowserEntry` 且识别重置为 Unknown，窗口内的行每 5 s 被重新识别一遍，识别器的打开/stat 占空闲 CPU 的主要部分（1k：1.9 s 对 0.27 s），Explorer 的格式标记也随之闪烁。
- **驻留越多空转越贵**：1M 目录驻留 10,000 行时，即使没有任何 I/O，泵与核心每回合的工作也有 0.7–1.1 s CPU/分钟。
- **超过上限的目录显示 paused**：1M 目录首个 Pass 到上限后，下一次自动校准被 `can_restart` 拒绝，视图状态变为 `paused`（`limit`，`awaitCapacityOrScopeChange`），即使用户什么也没做（与 C1 同源）。
- 这些都归入卡片 C4（及 C1）；它们不影响功能正确性，但新路径在空闲时持续耗电，旧路径不会。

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
| S3 | 1,000,000 | 新 | **1,000,001（全部）** | **是**（`completedTraversal`） | 同上（只有首页的 `dir/` 不在序） | 驻留始终 20,000 行（833 B/行），`retainedOnly` | 522 s，2,001 次 LIST |

\* 耗时含测试 sink 对每个事件做 JSON 计量的开销，只用于比较量级；新路径每“显示更多”一次（500 行）在 S3 上是一次 LIST。测试进程的 Rust 堆从 100k 的 22 MB 增长到 1M 的 112 MB，增长部分是测试自己用来判重的“已见名字”集合（约 100 B/名）；浏览器自身的驻留行始终是 20,000 行（计费约 16.7 MB），没有随推进增长。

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
| SFTP/FTPS | 旧路径没有 SFTP/FTPS。新路径 Driver 单遍：1M 在 0–100 ms RTT 下 SFTP 3.6–269 s（预读 4）、FTPS 2.1–34 s，内存 13–29 MB；一个生产 Slice 约 20 万项（SFTP）/ 32–43 万项（FTPS），之后从头重列（C7）。应用层未测（9.3） | 不涉及 Local/S3 的切换；SFTP/FTPS 的默认启用另需应用层测量 |

对照执行计划第 2 节补充（二）与 [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) 的 parity 规则：Local 与 S3 的可达条目都**没有少于**旧路径；排序上，S3 兼容端点的页内目录行位置（C2）属于“排序不如旧路径”，满足该规则的触发条件。是否据此把 WP13-A/WP13-C 列为 WP-F 的前置候选，还是修复 C2 或明确接受，由协调者在 #912 的 go/no-go 中决定；本文只提供数据。

## 9. SFTP/FTPS

### 9.1 SFTP：1M 目录、注入 RTT

正式 SFTP Driver（russh + 自有 v3 编解码）对 OpenSSH 10.3p1 容器的单遍列举；netem 加在服务端容器出口，即 RTT 增加相应毫秒数。harness 的 Slice 放宽到 400 s / 200 万项 / 20 万请求，以测完整遍历；每次 READDIR 返回 100 个名字，1M 共 10,007 个请求。`target/wpp-checks/sftp-rtt/`。

| 注入 RTT | 预读 4：全遍历 | 预读 4：首批 | 预读 8：全遍历 | 预读 8：首批 | 峰值 RSS |
| --- | --- | --- | --- | --- | --- |
| 0 | 3.6 s | 33 ms | 3.4 s | 21 ms | 28–29 MB |
| +25 ms | 80.2 s | 392 ms | 40.9 s | 338 ms | 29 MB |
| +50 ms | 141.0 s | 606 ms | 72.4 s | 591 ms | 29 MB |
| +100 ms | 269.1 s | 1,083 ms | 134.6 s | 1,091 ms | 29 MB |

- 全遍历时间 ≈ 请求数 / 预读 × RTT：预读加倍，时间减半；内存与 RTT 无关（约 29 MB，含测试进程）。
- **按 D8 的生产 Slice 换算一遍能列多少**（45 s、4,096 请求、2,000 批、64 MiB 源字节、预读 4）：SFTP Driver 的一批就是一个 READDIR 回复（`driver/sftp/operation.rs` 不跨回复合并；OpenSSH 每次 100 个名字），所以 2,000 批上限在 **20 万项**处最先生效，0/+25/+50 ms 时分别约 0.7/16/28 s 到达；+100 ms 时 45 s 墙钟先到，约 **16.7 万项**。4,096 请求（约 41 万项）与 64 MiB 源字节（每项约 154.5 B，约 43 万项）都更晚。D8 注释按每批 500 项推导的“一个 Slice 覆盖 100 万项”对 SFTP 不成立（卡片 C7）。
- SFTP 的目录句柄只在同一连接内有效（`ConnectionHandle`），新的操作重新登录、从头列举，所以这就是一次校准能观察到的范围；显示仍受驻留 20,000 行约束。首个窗口在 0.4–1.1 s 内到达（+25–100 ms），约 11 个 RTT。
- 建议：保留预读 4（D8 已采纳的较低并发，与服务端资源有关）；若要在高延迟链路上覆盖更多项，可把 SFTP 的预读改为 8（同样内存、时间减半），但这会把服务端并发翻倍，需 owner 裁决。

### 9.2 FTPS：注入 RTT

正式 FTPS Driver（显式 TLS、MLSD、EPSV）对 harness 的 Pure-FTPd（`pure-ftpd-raised` 配置）与 ProFTPD 容器各做一次完整列举（`container_perf_pass`：Slice 墙钟 300 s，项数与源字节不设上限，以测完整遍历）；延迟由共享服务端容器网络命名空间的 sidecar 以 netem 加在服务端出口。release 测试二进制，每格 1 次，`target/wpp-checks/ftp-rtt/`；load average 4.6–5.5（06:36–06:40）。

全遍历时间（括号内为首批时间）：

| 服务端 | 目录项 | 0 ms | +25 ms | +50 ms | +100 ms |
| --- | --- | --- | --- | --- | --- |
| Pure-FTPd | 100,000 | 0.26 s（14 ms） | 0.92 s（426 ms） | 1.79 s（786 ms） | 2.56 s（1,583 ms） |
| Pure-FTPd | 1,000,000 | 2.05 s（19 ms） | 3.05 s（435 ms） | 4.15 s（844 ms） | 7.37 s（1,613 ms） |
| ProFTPD | 100,000 | 3.06 s（73 ms） | 3.56 s（494 ms） | 4.16 s（915 ms） | 6.34 s（1,830 ms） |
| ProFTPD | 1,000,000 | 30.5 s（67 ms） | 31.0 s（564 ms） | 31.4 s（980 ms） | 34.4 s（1,833 ms） |

每次列举一次登录、2 次逻辑请求，全部以 `226` 与 TLS close_notify 合法结束（`ServerReported`）；1M 为 977 批（harness 每批约 1,024 项，生产每批最多 500 项），单批最大保留约 204 KiB；峰值 RSS 12.3–12.7 MB（整个测试进程），与规模和 RTT 无关。

- FTPS 列举是一个数据连接上的流：RTT 只作用于建立阶段（首批约 16–18 个 RTT：TCP、AUTH TLS、TLS 1.3、登录、PBSZ/PROT、EPSV、数据连接及其恢复的 TLS 会话）与 TCP 窗口爬升，不像 SFTP 每 100 项一个往返。+100 ms 时 Pure-FTPd 的 1M 只需 7.4 s（SFTP 预读 4 为 269 s）。
- ProFTPD 的 1M 约 30–34 s 且几乎不随 RTT 变化，客户端 CPU 只有 0.7–1.0 s：瓶颈在服务端生成 MLSD（约 3.3 万项/秒）。
- 首批时间 FTPS 高于 SFTP（+100 ms：1.6–1.8 s 对 1.1 s），因为控制与数据连接各有一次 TLS 握手。
- **按 D8 的生产 Slice 换算一遍能列多少**：FTPS 的 MLSD 不可续（`NonResumableStream`），通用 Slice 的 64 MiB 源字节先于 100 万项与 2,000 批生效：Pure-FTPd 每项约 155 B，约 **43 万项**；ProFTPD 每项约 211 B，约 **32 万项**。45 s 墙钟在实测速率下不会先到（ProFTPD 约 10 s 读完 32 万项）。D8 注释里“一个 Slice 覆盖 100 万项”的推导对 FTPS 同样不成立（卡片 C7）。

### 9.3 SFTP/FTPS 的应用层测量方法（本轮未做）

应用层首屏与校准需要 SFTP/FTPS Connection 设置、vault 凭证与已确认的主机密钥/证书指纹；本轮只测 Driver 单遍。下一轮建议：用 harness 的容器与一次性凭证，按 2.1 的子进程方式驱动 `ApplicationBrowser` 的 SFTP/FTPS 引擎，测首屏、窗口推进、校准节奏（60/300/600 s 下限）对登录配额的消耗，以及 RTT 下的首屏；S3 的请求归属方法同样适用（容器侧日志或连接计数）。

## 10. 与 D8 数值和计划目标的对照

| 项 | D8 值 / 计划目标 | 测量 | 判断 |
| --- | --- | --- | --- |
| WP8：事件到 UI 的 p95 | < 1 s | 调整后 40 项 p95 37 ms、200 次/秒改写 p95 51 ms；4,000 项 p95 163–239 ms；子目录 1,000 次/秒写入 2 次中 1 次冻结 | 常规负载满足；持续高频写入下不满足（C6） |
| WP8：百万目录的内存上界 | 有界 | 物理占用峰值 14 MB、Rust 堆 6.7 MB（100k 与 1M 相同）；计费预留 74.9 MB | 满足，与 N 无关 |
| WP9：每轮请求数 ∝ 窗口数 | 不随目录规模增长 | 每轮 min(窗口数, 3)，扫完约等于窗口数，1k/100k/1M 完全相同 | 满足 |
| UI 窗口 | 默认 50 / 最大 500 | 两种窗口都用到；500 行快照按 4 个 128 行分段发送 | 保持 |
| 驻留 | 20,000 行 / 32 MiB | 计费 746–833 B/行（20,000 行约 16.7 MB），实测堆约 0.8–1.1 KB/行 | 保持，约 2 倍余量 |
| Local 扫描/可见可达 | 10,000 / ≥ 5,000 | 新路径可达 10,000（旧路径 5,000） | 保持；超过上限后的行为见 C1 |
| 原生批 | 500 / 8 MiB | S3 每页 500；Local 每次补充约 315 项 | 保持 |
| `background_recognition` | 16 次/秒 | 50 行识别 2.9–4.3 s | **已调为 256**（6.3） |
| `background_calibration` | 32 次/秒 | Local 重扫被速率截断后冻结 | **已调为 512**（6.4） |
| FSEvents 合并延迟 / 脏跟进 | 50 ms / 100 ms | 安静中位数 16 ms、p95 37 ms | 保持 |
| Local 周期校准 | 5/15/60 s（可见/展开/后台） | 已跟踪时仍每 5 s 全量重扫，并触发重新识别；空闲 1.9 s CPU/分钟 | 建议跟踪时改为 60/300/600 s（C4，需代码） |
| 泵兜底间隔 | `foreground_direct.max_wait` 100 ms | 空闲约 29 次唤醒/秒 | 建议按最近截止时间睡眠（C4，需代码） |
| `limited_scope_requalification_interval` | 600 s | 超过上限的目录 10 分钟内拒绝显式刷新 | 建议显式手势不受此限（C1，需代码）；自动校准保持 600 s |
| `restart_attempts` | 1 | 一次中断的脏重扫即冻结 | 由 C6 处理计数方式；数值本身保持 |
| S3 校准节奏与配额 | 30/60/120 s；每 Binding 每分钟 4 次，后台 3 次 | 16 个窗口 6 个配额分钟轮完 | 保持；UI 不应暗示更快的新鲜度 |
| S3 前向 Slice | 由 32 MiB `retained_bytes` 预付收窄 | 首屏后预取 11 页（5,500 项） | 建议预取页数单列为 D8 值（C5） |
| Slice（SFTP/FTPS） | 45 s、4,096 请求、2,000 批、100 万项、64 MiB 源字节；SFTP 预读 4 / 8 MiB | 一个 Slice 实际约 20 万项（SFTP，批数上限；+100 ms 时墙钟约 16.7 万）、32–43 万项（FTPS，源字节上限）；内存 13–29 MB | 数值可保持；“一个 Slice 覆盖 100 万项”的注释推导不成立，按 C7 调整或记为实际上界（WP13 裁决） |

## 11. 建议的数值调整（附数据）

已在本分支调整（`policy.rs`）：

| 值 | 原值 | 新值 | 依据 |
| --- | --- | --- | --- |
| `scheduler.background_recognition.requests_per_interval` | 16 | 256 | 50 行识别：Local 4.34/3.29/3.20 s → 0.27/0.48/0.70 s；S3 2.9 s → 11 ms（唤醒修复后 10–69 ms） |
| `scheduler.background_calibration.requests_per_interval` | 32 | 512 | 4,000 项目录 36/40、40/40 未见 → 0/80；40 项改写负载 p95 336–443 ms → 51 ms；子目录高频写一次 p95 685 ms → 50 ms（另一次仍冻结，C6） |

建议但未改（需要代码或裁决）：Local 跟踪时的校准节奏 60/300/600 s（C4）；泵空闲时按截止时间睡眠（C4）；S3 首个 Slice 的预取页数 2（C5）；显式刷新绕过 `limited_scope_requalification_interval`（C1）；SFTP/FTPS 一个 Slice 的批数与源字节上界（C7；若要覆盖 1M，SFTP 批数 ≥ 10,001 或合并回复、源字节 ≥ 256 MiB）。SFTP 预读保持 4（+25–100 ms 下改为 8 可把全遍历时间减半，内存不变，但服务端并发翻倍，需 owner 裁决）。其余 D8 值保持。

## 12. 切换默认路径的性能条件：逐条判断

| 条件 | 结论 | 说明 |
| --- | --- | --- |
| Local 首屏与常见操作不劣于可用水平 | **满足** | 首屏 4–7 ms、翻页约 3 ms、展开约 6 ms（6.1 修复后），都低于一帧；比旧路径慢几毫秒 |
| Local 展开 parity | **满足（本分支修复后）** | 修复前每次首次展开都停在 ContinuationInvalid |
| Local 刷新 parity | **不满足** | 超过 10,000 项的目录刷新被拒绝 10 分钟（C1） |
| Open 之前的识别 | **基本满足（调整后）** | 50 行 0.27–0.70 s（旧路径约 3 ms）；C3 可进一步改善 |
| WP8 事件到 UI p95 < 1 s | **常规满足，高负载不满足** | 子目录持续 1,000 次/秒写入时可能永久冻结（C6） |
| WP8 百万目录内存上界 | **满足** | 14 MB 物理占用，与 N 无关 |
| 空闲能耗 | **不满足（相对旧路径）** | 约 29 次唤醒/秒、0.2–1.9 s CPU/分钟；旧路径为 0（C4） |
| S3 首屏 | **满足（本分支修复后）** | 与旧路径持平；修复前偶发 +100 ms |
| S3 翻页/展开/刷新 | **满足，有代价** | 翻页约 2 ms、展开 7–27 ms；刷新与预取的请求多于旧路径（C5） |
| WP9 每轮请求 ∝ 窗口数 | **满足** | 与目录规模无关 |
| 大目录可达范围 | **满足（不倒退）** | Local 5,000 → 10,000；S3 20,000 → 全部 |
| 显示顺序 | **S3 兼容端点部分倒退** | 页内目录行位置（C2）；Local 两者同为未排序 |
| SFTP/FTPS 高延迟链路（不属于本次切换） | **Driver 层可用** | 首批 0.3–1.8 s（+25–100 ms）；1M 全遍历 SFTP 41–269 s、FTPS 3–34 s；一个 Slice 约 20 万 / 32–43 万项（C7）；应用层未测 |

**总体**：本分支的两项代码修复（6.1、6.2）与两项数值调整（6.3、6.4，后者同时修复了 Local 实时视图冻结）之后，性能本身不再阻断切换；仍需在切换前处理或明确接受的是 C1（大目录刷新）、C6（高频写入下的冻结）与 C4（空闲能耗），以及 C2（S3 兼容端点页内顺序）。这些都需要协调者安排或裁决；WebView 渲染与原生验收仍须另做。

## 13. 复现

在本 worktree 根目录运行（沙箱外；fixture 与日志都在 `target/wpp-checks/`）：

```bash
# 对照、可达范围、空闲（计数分配器）
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_compare_local -- --ignored --nocapture
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_compare_s3 -- --ignored --nocapture
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_reach -- --ignored --nocapture
cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_idle -- --ignored --nocapture
# FSEvents（不带计数分配器）
cargo test -p prisena-core --locked --release wpp_fsevents_latency -- --ignored --nocapture
# S3 核心层可达量与窗口缩放
cargo test -p prisena-core --locked --release wpp_s3_core -- --ignored --nocapture
# SFTP：1M、预读 4/8、注入 RTT
cd spikes/storage-browser-sftp && SB_LIST_NETEM_MS="0 25 50 100" SB_LIST_DIRS=d1m SB_LIST_READAHEADS="4 8" SB_LIST_WALL_SECONDS=400 ./run.sh --driver --only list
# FTPS：100k/1M、注入 RTT（BIN 为 `cargo test -p prisena-core --locked --release --no-run` 打印的测试二进制）
cd spikes/storage-browser-ftp && python3 -I harness/run.py up && mkdir -p ../../target/wpp-checks/ftp-rtt
docker run --rm --net=container:prisena-ftp-spike-proftpd --cap-add NET_ADMIN \
  --entrypoint tc prisena-sftp-spike:openssh-10.3p1 qdisc add dev eth0 root netem delay 50ms
PRISENA_FTP_HARNESS_CONFIG=$PWD/work/config.json PRISENA_FTP_HARNESS_OUT=$PWD/../../target/wpp-checks/ftp-rtt/proftpd-n1m-rtt50.json \
  PRISENA_FTP_HARNESS_SERVER=proftpd PRISENA_FTP_HARNESS_PATH=/n1m \
  "$BIN" --ignored --exact workspace_browser::driver::ftp::harness::container_perf_pass --test-threads=1
docker run --rm --net=container:prisena-ftp-spike-proftpd --cap-add NET_ADMIN \
  --entrypoint tc prisena-sftp-spike:openssh-10.3p1 qdisc del dev eth0 root
python3 -I harness/run.py down
```

FTPS 的完整循环（两个服务端 × 两个目录 × 四个 RTT，`/usr/bin/time -l` 记 RSS）在本 worktree 的 `target/wpp-checks/ftp-rtt.sh`，不提交；sidecar 镜像由 SFTP harness 构建。

环境变量：`PRISENA_WPP_SIZES`、`PRISENA_WPP_RUNS`、`PRISENA_WPP_IDLE_SECONDS`、`PRISENA_WPP_S3_KEYS`、`PRISENA_WPP_SCENARIOS`。诊断：`wpp_fsevents_probe_diagnosis`、`wpp_fsevents_sequence_diagnosis`。测完删除 `target/wpp-checks/fixtures.noindex/`（百万项目录）。
