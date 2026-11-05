# 通用存储浏览器：默认切换前的性能与 parity 证据（WP-P）

> **WP-L harness retirement, 2026-11-05:** the published values and original
> source/result identities below remain unchanged. The current harness runs
> Browser cohorts only; reproduce dual-path comparisons from the exact historical
> checkpoint in the [retirement record](storage-browser-legacy-harness-retirement-20261105.md).

日期：2026-10-31 至 2026-11-01。

**状态**：测试环境的性能证据与 parity 对照，**不是原生应用验收**，也不授权切换默认路径。所有时延都在 Host 进程内测到“核心已发布、测试 sink 已应用”为止；Tauri Channel 传输与 WebView 渲染不在其中（第 2.8 节）。D8 数值已于 2026-10-31 由 owner 授权委托采纳，可由测量修正；本文给出依据测量的修正建议与已做的调整。

- 计划与卡片：[执行计划](storage-browser-execution-plan-20261029.md) §2（D8）、WP8/WP9 卡片、§9（双轨开关）；map [#912](https://github.com/prisena/prisena/issues/912)。
- 数值来源：[ADR-0238 D8](../decisions/0238-revise-storage-browser-contract-v2.md)、`crates/prisena-core/src/workspace_browser/policy.rs`、[ARCHITECTURE](../ARCHITECTURE.md) 的 Storage Browser 各子节、[SFTP](../SFTP_CONNECTIONS.md) 与 [FTPS](../FTPS_CONNECTIONS.md) 连接指南。
- 代码基线：本分支 `sb/wpp-performance`，现基于 main `980368ca`。测量在 rebase 之前进行，当时基于 `893bc680`；两者之间 `workspace_browser/` 没有改动。独立评审（2026-11-01）之后的修复见第 6 节，它们改动的行为在相应小节注明是否复测。

## 摘要

**测了什么**：Local 1k/100k/1M 与 S3（loopback 兼容端点）的新旧对照（首屏、Open 前识别、翻页、刷新、展开、内存、调用与请求数）；WP9 窗口刷新的请求缩放（核心层）；FSEvents 事件到核心发布的时延（含两种持续写入负载）；空闲 60 s 的 CPU 与唤醒；Local/S3 100k/1M 的可达范围与排序；SFTP 1M、FTPS 100k/1M 在 0/25/50/100 ms 注入 RTT 下的 Driver 遍历。

**主要数字**（中位数或范围，详见各节）：

| 项 | 旧路径 | 新路径 |
| --- | --- | --- |
| Local 首屏（1k/100k/1M，批次 3） | 1.2–1.7 ms | 4.1–5.4 ms |
| Local 翻页 / 展开 | 0.07–0.08 / 0.33–0.62 ms | 2.5–2.8 / 5.6–6.5 ms（展开在 6.1 修复后） |
| Local 1M 内存（物理占用峰值） | 3.9 MB | 14 MB（100k 与 1M 相同） |
| 识别首屏 50 行（Open 前） | 2.2–2.3 ms | Local 0.30–0.48 s、S3 10–69 ms（调整前 2.9–4.3 s） |
| S3 首屏（唤醒修复后） | 121–157 ms | 123–158 ms |
| WP9 每轮请求 | — | min(窗口数, 3)，与 1k/100k/1M 无关 |
| FSEvents p95（目标 < 1 s） | 无实时更新 | 40 项 37 ms；200 次/秒改写 51 ms；4,000 项 163–239 ms；子目录 1,000 次/秒写入 2 次中 1 次冻结 |
| 空闲（6.5 修复之前测得） | 约 0 | 约 29 次唤醒/秒、0.2–2.2 s CPU/分钟 |
| 可达范围（1M） | Local 5,000、S3 20,000 | Local 10,000、S3 全部（2,001 次 LIST，驻留恒为 20,000 行） |
| SFTP 1M 全遍历（预读 4） | — | 3.6 / 80.2 / 141.0 / 269.1 s（0/25/50/100 ms），约 29 MB |
| FTPS 1M 全遍历 | — | Pure-FTPd 2.1 / 3.1 / 4.2 / 7.4 s；ProFTPD 30.5–34.4 s（服务端限速）；约 12.6 MB |

**缺陷与调整**：
- 修复三个代码缺陷：Local 子目录首次展开停在 `ContinuationInvalid`（6.1）；运行器先唤醒后入队，使泵退回 100 ms 兜底（6.2，S3 首屏偶发 +100 ms）；重新观察把未变化文件的识别重置为 Unknown，Explorer 因此反复丢掉格式图标和 Open（6.5，原 C4(c)，评审后修复）。
- 按测量调整两个 D8 值：`background_recognition` 16 → 256 次/秒（6.3）、`background_calibration` 32 → 512 次/秒（6.4，同时修复 Local 实时视图冻结）。评审后这两个值只对 LocalVolume 超过 visible 速率，远程账户不超过 visible，WebView 也不能再选后台类（6.6）。
- 另有七张卡片 C1–C7（6.7），以及只记录的评审项（6.8）。

**对切换的判断**（第 12 节）：单窗口、本地 SSD、常规负载下，测量指标达标（首屏、翻页、展开、内存、WP8 的 p95、WP9 的请求缩放）。但这不等于可以切换：
- C1（超过扫描上限的 Local 目录刷新被拒）、C4（空闲能耗）、C6（高频写入与多个目录共享速率时实时视图冻结）是切换前必须修的 P1。
- C2（S3 兼容端点页内顺序）按 ADR-0243 的 parity 规则是切换门槛；协调者裁定直接修 C2，不因此触发 WP13。
- C3 在网络卷上的影响没有测，暂按 P1 对待。
- 网络卷、多窗口空闲成本、WebView 渲染与原生验收都不在本文测量范围内。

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

用仓库的容器 harness 驱动正式 Driver：SFTP 为 `spikes/storage-browser-sftp/run.sh --driver --only list --keep-image`（本 WP 加了 `SB_LIST_NETEM_MS`、`SB_LIST_DIRS`、`SB_LIST_READAHEADS`、`SB_LIST_WALL_SECONDS`），netem 加在服务端容器出口；FTPS 用 `harness/run.py up` 起服务端，再以 `container_perf_pass` 逐次运行，延迟由共享该容器网络命名空间、带 `NET_ADMIN` 的 sidecar（SFTP harness 镜像里的 `tc`）注入（`target/wpp-checks/ftp-rtt.sh`）。

### 2.8 不在 Host 内测量的部分

本文所有“可见”都止于 Host 内的 sink 应用事件。之后还有：serde 序列化（已计入，sink 收到的就是原始 `BrowserEvent`）、Tauri Channel IPC、WebView 端 reducer 与虚拟列表渲染。事件体积记录在原始数据中（例如 Local 50 行快照约 3 KB/事件，一个对照场景合计约 0.45 MB），可据此估计 IPC 成本；WebView 渲染须在原生验收中用 Instruments/Web Inspector 另测，Browser Mock 不能代替。

## 3. 原始数据

全部在本 worktree 的 `target/wpp-checks/`（不提交）：

| 内容 | 位置 |
| --- | --- |
| 每次运行的 JSON 行（含 meta：profile、feature、负载） | `raw/{compare-local,compare-s3,reach,idle,fsevents}-<profile>-<UTC>.jsonl` |
| 调整前（识别 16 次/秒）的对照 | `raw/compare-local-release-20261031T165246Z.jsonl`、`runs-before/` |
| 调整后（256 次/秒）的对照，批次 2（高负载、唤醒修复前） | `raw/compare-local-release-20261031T170249Z.jsonl`、`raw/compare-s3-release-20261031T170140Z.jsonl` |
| 调整后、唤醒修复后的对照，批次 3（4.1–4.3、5.3 所用） | `raw/compare-local-release-20261031T172445Z.jsonl`、`raw/compare-s3-release-20261031T172337Z.jsonl` |
| FSEvents 顺序诊断（6.4，评审后补存） | `runs-fsevents-seq/sequence-{1,2}.log`（`WPP_SEQ` 行）、`load-*.txt` |
| 评审修复后的单元测试 | `review-fixes/*.log` |
| 批次日志与负载 | `runs/*.log`、`runs/load.log`、`runs-before/load.log` |
| S3 核心层可达量与缩放 | `runs/s3-core-*.log`（`WPP_S3_CORE_*` 行） |
| SFTP/FTPS | `sftp-rtt/`、`ftp-rtt/` |

复现命令见第 13 节。

## 4. 结果：Local

### 4.1 首屏与常见操作（release，识别调整与唤醒修复之后，3 次；批次 3）

数据来自批次 3 的 `raw/compare-local-release-20261031T172445Z.jsonl`（01:24，开始与结束时 1 分钟 load average 5.8 与 8.2，在唤醒修复之后）。此前这里用的是批次 2 的 `…170249Z.jsonl`：开始时 1 分钟 load average 83.9，且在唤醒修复之前（评审 F2）；结论不变，数字以本表为准。

“首屏”含冷启动 Root 构造；“识别”为首屏 50 行全部得到识别结果（Open 之前的识别）；“翻页”为“显示更多”一个 50 行窗口（3 次运行共 36 次的中位数与最近秩 p95）；“刷新”为显式刷新到新 Pass 结束；“展开”为从展开手势到子目录 50 行可见。中位数（最小–最大），单位 ms。

| 目录项 | 路径 | 首屏 | 识别 50 行 | 翻页 | 刷新 | 展开 |
| --- | --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 | 1.32（1.14–4.28） | 2.24（1.92–4.55） | 0.08（p95 1.10） | 0.48（0.39–0.61） | 0.33（0.32–0.42） |
| 1,000 | 新 | 5.42（4.43–6.55） | 296（246–338） | 2.46（p95 3.14） | 16.0（14.8–17.1） | 6.27（5.51–6.42） |
| 100,000 | 旧 | 1.18（1.13–2.16） | 2.15（1.98–19.8） | 0.07（p95 1.01） | 0.48（0.39–0.62） | 0.35（0.28–0.71） |
| 100,000 | 新 | 5.43（4.60–5.56） | 482（448–580） | 2.54（p95 3.61） | **被拒绝**（C1） | 5.61（3.82–6.32） |
| 1,000,000 | 旧 | 1.67（1.40–2.21） | 2.27（2.26–26.3） | 0.07（p95 1.12） | 0.66（0.64–1.10） | 0.62（0.47–0.98） |
| 1,000,000 | 新 | 4.07（3.99–10.6） | 451（445–597） | 2.84（p95 5.39） | **被拒绝**（C1） | 6.45（6.11–8.89） |

- 新路径首屏比旧路径慢约 2.4–4.3 ms，翻页约 2.5 ms、展开约 6 ms，都在一帧（16 ms）以内；首屏与目录规模无关（读取前若干 `getattrlistbulk` 批即发布）。
- 新路径首个有界 Pass（1M/100k 停在 10,000 项扫描上限）在首屏后 0.40–0.56 s 内完成，与识别并发；1k 目录 8–12 ms。
- 调整前（识别 16 次/秒，5 次，批次 1，低负载）：识别 50 行为 **4.34 s**（1k）、**3.29 s**（100k）、**3.20 s**（1M），旧路径 2–4 ms；首屏、翻页、展开与调整后同一量级（见原始数据 `compare-local-release-20261031T165246Z.jsonl`）。
- 本表在本轮评审修复（6.5 的识别保留、F5 的速率作用范围）之前测得；这两项不改变首屏、翻页、展开与首次识别的路径，未重测。

### 4.2 内存上界（1M 目录）

子进程整个生命周期的峰值（含首屏、识别、扫描到上限、12 次翻页与刷新），中位数；与 4.1 同一批次（`…172445Z.jsonl`）：

| 目录项 | 路径 | 物理占用峰值 | 最大 RSS | Rust 堆峰值 | 新路径计费预留峰值 |
| --- | --- | --- | --- | --- | --- |
| 1,000 | 旧 / 新 | 3.9 / 5.8 MB | 10.5 / 15.2 MB | 0.39 / 1.17 MB | 59.0 MB |
| 100,000 | 旧 / 新 | 3.9 / 13.9 MB | 10.5 / 23.3 MB | 0.39 / 6.72 MB | 74.9 MB |
| 1,000,000 | 旧 / 新 | 3.9 / 13.8 MB | 10.5 / 23.2 MB | 0.39 / 6.72 MB | 74.9 MB |

新路径的内存与 N 无关：100k 与 1M 相同，因为扫描上限 10,000 项、驻留上限 20,000 行先于 N 生效。计费预留是策略信封（调度器的保留上限），不是实际堆；实际 Rust 堆峰值 6.7 MB，物理占用 14 MB。旧路径懒读（只读到当前页），所以更小。

### 4.3 本地调用量（feature 计数，1M，单个对照场景）

批次 3 中 1M 队列第 0 次运行（`…172445Z.jsonl`）。此前这里标为 1M 的新路径一行实际是 100k 队列的数据（23,984 / 37 / 10,000 / 4,061 / 1,086，评审 F3），数值相近，已更正：

| 路径 | 目录打开 | 批读调用 | 读到的项 | stat | 卷查询 |
| --- | --- | --- | --- | --- | --- |
| 旧 | 60 | 702（`ReadDir::next`） | 702 | 23 | 2 |
| 新 | 23,564 | 37（`getattrlistbulk`） | 10,000 | 3,989 | 1,066 |

新路径的目录打开主要来自识别：每个被识别的行重新从 Root 逐级打开父目录并校验身份（`RootHandle::observed_candidate`、`HeldCandidate::open`，外加目录识别式的再打开与应用层的再次打开），约 30 次打开/行；扫描本身只有 37 次批读。本地 SSD 上这是微秒级成本，但在网络卷上每次打开是一次往返（见 6.7 的 C3）。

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
- **测试**：`driver::local::tests::core_first_child_observation_restarts_after_adopted_finding`（真实 Local Driver + 核心，展开 `child/` 后得到 3 行且 `CompletedTraversal`）；修复前失败、修复后通过。修复后新路径展开 1k/100k/1M 子目录的中位数为 5.6–6.5 ms（4.1 节，批次 3）。评审在回退修复后复现了失败（状态为 `Partial{Cancelled, restartRequired}`），恢复后通过。

### 6.2 已修复：运行器消息先唤醒、后入队，泵退回 100 ms 兜底计时器

- **现象**：S3 新路径首屏呈双峰，约 125 ms 或约 225 ms（1k 键调整后 5 次中 5 次为 227–232 ms），多出的恰好是泵的 100 ms 兜底间隔（`foreground_direct.max_wait`）。
- **定位**：`application/wake.rs` 的 `WakeDriver` 在 Driver 的 `prepare`/`next`/`finish` 返回时就 `notify_one()`，而 `settle.rs` 的运行器在此之后才把 `Ready`/`Step`/`Finished` 写入通道。泵若在两者之间完成一轮，就看不到消息，也不会再被唤醒，只能等兜底计时器。任何交接都可能命中；S3 首屏因为准备阶段较长而最明显。
- **修复**：`Launch` 增加 `wake`，运行器在每条消息（Ready、Step、Paused、Finished、PreparationFailed）入队之后再通知；`StorageBrowser::set_wake` 由应用层在 Local、S3、SFTP、FTPS 四处安装时设置。`WakeDriver` 的提前通知保留（多一次空转无害）。Mounted Root Check 自己等待通道，不需要泵。
- **测试**：`core_tests::runner_messages_wake_the_pump_only_after_enqueue`：只在收到通知时 `poll` 的泵（没有兜底计时器）必须仅靠唤醒完成首个观察。修复后复测见 5.3。

### 6.3 已按测量调整：后台识别速率 16 → 256 次/秒（D8；评审后只对 LocalVolume 生效）

- **现象**：新路径识别首屏 50 行需 3.2–4.3 s（Local）、2.9 s（S3），旧路径 2–4 ms；500 行窗口约 31 s。原因是 `background_recognition: fairness(1, 30_000, 16)` 每秒只放行 16 个候选（`browser/recognition.rs` 的 `admit_rate`）。
- **调整**：`policy.rs` 改为 256 次/秒（仍是 1 个 permit 串行）。调整后识别 50 行：Local 296 ms（1k）/482 ms（100k）/451 ms（1M）（批次 3，4.1），S3 10–69 ms（唤醒修复后，5.3）。R5 回归测试用多于速率上限的候选（`cap + 10` 个），断言放行不超过上限、下一个间隔恢复放行；评审后先等过当前的固定限速窗口再开始，并按经过的窗口数断言，不再依赖进程级窗口的起点（评审 F7）。
- **作用范围**（评审 F5，见 6.6）：256 等于 visible 速率；远程账户在这个类上不超过 visible。远程识别只按名字判断、不做 I/O。
- **未测**（评审 F5(c)）：Local 识别每个候选约 30 次以上目录打开（4.3、C3），所以网络卷上的 Local Root 每秒最多可能有约 7,700 次元数据往返（256 × 30），是调整前的 16 倍，没有测。6.5 修复之后，未变化的文件不再在每次校准后重新识别，稳态负载大幅下降；突发上限仍是每秒 256 个候选。
- **剩余差距**（卡片 C3）：每个候选一个泵回合、一个 blocking 任务、一次 Patch 与一次 ACK，约 5 ms/行；与首个 Pass 并发时更慢。批量识别与合并 Patch 才能接近旧路径的毫秒级。

### 6.4 已按测量调整：后台校准速率 32 → 512 次/秒（D8），修复 Local 实时视图冻结

- **现象**（只在 release 构建出现，debug 太慢不触发）：4,000 项目录里接连创建文件（间隔 10–59 ms），前 4 个在 97–488 ms 内可见，之后视图停在 `paused`（`limit`，`awaitCapacityOrScopeChange`），后续变化 5 s、乃至 180 s 内都不出现（两次各 36/40 未出现；同时有 200 次/秒改写负载时 40/40 未出现）。小目录（40 项）不受影响。
- **定位**：Local 的脏跟进与周期校准用 `BackgroundCalibration` 类；每次 `getattrlistbulk` 补充都要经 `authority.rs` 的 `admit_request` → `scheduler.admit_rate`（本次测得每次补充 315 项，4,000 项重扫约 13 次请求）。release 下重扫很快，100 ms 一次脏跟进就超过每秒 32 次的类速率，重扫以 `Limit(Requests)` 中断、`restart_required`；`reconcile.rs` 的 `finished_slice` 把“未超过上次峰值的中断重扫”记为无进展，`restart_attempts` 达到 1 就设 `ProgressLimited(RepeatedNoProgress)`，此后 `can_restart` 一律拒绝，视图冻结。
- **调整**：`policy.rs` 把 `background_calibration.requests_per_interval` 改为 512（一个 permit 不变），足以每 100 ms 重扫一次 10,000 项上限的目录。新增守护测试 `driver::local::tests::local_rescans_fit_the_background_calibration_rate`。
- **作用范围**（评审 F5）：这个类只由 Local 的 `Reconcile` 与 `RequalifyLimitedScope` 使用（`browser.rs` 的类选择）；远程来源按 lease 的 interest 定类，不使用它。此前这里写的理由“S3/SFTP/FTPS 的后台工作另受凭证配额与 Slice 约束”不对。评审后，远程账户在这个类上不超过 visible 速率，WebView 的非手势 Observe 也不能再选这个类（6.6）。
- **复核**（评审 F4）：此前写的“12/12 可见，调整前 4/12”没有保存原始输出。评审后用同一个 release 测试二进制（06:23 构建，Local 速率 512，与本分支相同）重跑 `wpp_fsevents_sequence_diagnosis` 两次：24/24 可见，20–327 ms（`runs-fsevents-seq/sequence-{1,2}.log`，load average 5.8–8.1）。调整前（32 次/秒）的“4/12”没有原始记录，已删去；调整前的冻结以 7.1 的场景数据为准（4,000 项目录 36/40、40/40 未见）。场景结果见 7.1。
- **剩余风险**（卡片 C6，评审 F6）：512 次/秒是同一 Root 所有目录共享的窗口（无 Binding 时 `connection` 等于 Root id，另按 owner + root 累计）。同一 Root 有多个目录同时达到扫描上限并持续变化时，仍会冻结：评审的测试草稿 `wpp_review_two_dirty_ceiling_directories_fit_the_shared_calibration_rate`（评审 `repro.patch`，按协调者裁定不并入本分支）中，两个这样的目录每秒需要 2 × 32 × 10 = 640 次补充，共享的 512 拒绝其中 128 次；被拒的重扫以 `Limit(Requests)` 中断，按上面的机制进入 `ProgressLimited`。四个 4,000 项目录需要约 520 次/秒，同样超出。名字很长时一次补充只装几十项，所需请求更多。结构性修复归入 C6：速率拒绝按区间退避重试，不计为无进展；由切换前的修复包处理。

### 6.5 已修复（评审后）：重新观察把未变化文件的识别重置为 Unknown（原 C4(c)，P1 parity）

- **现象**（评审 F1）：对同一个未变化的文件，每次重新观察（周期校准、脏重扫、watch 重基线）都会在 `projection.rs` 重建 `BrowserEntry { recognition: Unknown }`。Explorer 只在 `candidates` 时显示格式图标并允许 Open（`StorageBrowserTree.tsx`），所以每次校准后，可见目录里已识别的 Parquet 行都会失去格式图标和 Open，直到识别重做完：50 行约 0.3–0.5 s，500 行窗口按 C3 约 2.5–6 s，接近 5 s 的校准周期。这是相对旧路径可见的 parity 倒退，此前被归入 C4 的能耗。
- **修复**：`projection.rs` 在 Newer 证据重建行时，如果是同一个文件（新旧都是 File，身份、大小、修改时间与 ETag 都相同，修改时间必须存在），且没有 capability 变化或替换，就保留已完成的识别结果（`Candidates` 或 `NotTarget`）；`Checking`、`Unavailable`、目录与其他类型照旧重新识别。改动只在 `projection.rs` 的行重建处，约 30 行。
- **测试**：评审的复现测试 `application::migration_tests::wpp_review_calibration_keeps_recognition_of_an_unchanged_row` 并入为回归测试。它在 `de48fcb6` 上失败（重新观察后识别回到 `Unknown`，评审日志 `run-repro2.log`）；修复后通过：609 ms 后发生一次重新观察，识别仍为 `Candidates{parquet}`（`review-fixes/targeted.log`）。
- **影响与未测**：识别器只处理 `Unknown` 行，所以未变化的文件不再在每次校准后重新识别。7.2 的空闲数据是修复前测的：Local 1k 含识别时每分钟 1.9–2.2 s CPU、12.8 万次目录打开，其中识别约占 12.6 万次（不装识别器时 2,532 次、0.27 s）。修复后预计接近“不装识别器”一行，但没有重测：磁盘紧张，没有做新的 release 构建。

### 6.6 已调整（评审后）：两个后台类的上调只作用于 LocalVolume（评审 F5）

- **问题**：6.3、6.4 的速率是类级的。非手势 Observe（WebView 可以发送）在 `decode_command` 里只拒绝 `ForegroundDirect`，因此可以携带 `backgroundCalibration`；远程 lease 一旦落在这个类，它的 LIST 或 READDIR 就按每秒 512 次放行，高于 visible（256）和 expanded（128），类的次序被倒置。按现行前端（只发 `visibleDirectory` 与 `expandedDirectory`），远程请求量没有被放大。
- **修复**：
  - `scheduler.rs`：`Account` 增加 `local`（没有 Binding 即 LocalVolume；每个远程 Driver 都在 SourceTraits 里报告 BindingRevision）。新函数 `Scheduler::requests_per_interval` 在两个后台类上把远程账户钳在 visible 速率以内，限速准入与可用性检查都改用它。Local 保持 512 与 256。
  - `application.rs`：`decode_command` 的非手势 Observe 只接受 `visibleDirectory` 与 `expandedDirectory`，后台类与前台类一样拒绝为 `InvalidRequest`。所以 WebView 能选的类在任何端点上都不超过 visible。
  - 远程端点的识别速率因此是 min(256, 256) = 256，与 visible 相同。远程识别只按名字判断、不做 I/O，保留这个值可以保住 S3 识别的改善（2.9 s → 10–69 ms）。远程的校准类实际没有使用者，上限为 256。
- **测试**：评审的复现测试 `application::migration_tests::wpp_review_webview_selectable_classes_do_not_outrank_visible_rate` 并入为回归测试（在 `de48fcb6` 上失败）。新增 `core_tests::background_rates_above_visible_apply_to_local_accounts_only`：远程账户在两个后台类上的上限与实际准入都等于 min(类速率, visible)，Local 保持类速率。

### 6.7 卡片（交协调者；需要设计裁决或较大改动）

评审（2026-11-01）后的协调者裁定：C1、C4、C6 是切换前必须修的 P1；C2 按 ADR-0243 的 parity 规则是切换门槛，直接修 C2 本身，不因此触发 WP13；C3 在网络卷上的影响未测，暂按 P1；原 C4(c) 已拆出并在本分支修复（6.5）。

| 卡片 | 优先级 | 问题与数据 | 代码位置 | 建议 |
| --- | --- | --- | --- | --- |
| **C1** 超过扫描上限的 Local 目录里，显式刷新被拒绝 | P1（parity） | 100k/1M 目录首个 Pass 到 10,000 项上限后为 `coverageLimited`；用户刷新得到 `paused`（`limit`，恢复 `awaitCapacityOrScopeChange`），10 s 内没有新 Pass（5 次/5 次）。旧路径刷新 0.5–1.0 ms。同一闸门也让该目录在 10 分钟内没有周期校准 | `reconcile.rs` `can_restart`（`CoverageLimited => requalify && now >= requalification_at`），`browser.rs` `queue` 返回 `RepeatedNoProgress`；`limited_scope_requalification_interval = 600 s` | 显式 `ExplicitRetry` 手势不受 `requalification_at` 限制；自动校准保留 600 s。注意代码有两条路径（评审 F12）：刷新时没有操作在运行，以 `InitialEnumeration` 入队、走前台类；已有操作在运行时，Local 被记为 `deferred_refresh(explicit) = Reconcile`，随后在 `browser.rs` 的类选择里归入 `BackgroundCalibration`（1 个 permit、后台优先级），用户手势与后台重扫争同一个 permit。修法应让被延后的显式刷新保留前台类，再受前台速率与 Slice 约束。需要核心行为裁决，非 wire 变更 |
| **C2** S3 兼容端点的页内顺序 | P1（切换门槛）：按 ADR-0243 的 parity 规则属于“排序不如旧路径”；协调者裁定直接修 C2，不因此触发 WP13 | 每个 500 项原生页里 CommonPrefixes 排在 Contents 之后，`dir/` 显示在第 499 行（旧路径第 0 行，旧路径每页按名字排序）。AWS 通用桶在核心里按字节序合并，不受影响 | `driver/s3/mod.rs` `validate_page` 的兼容分支保留服务端顺序；`directory_buckets_are_not_qualified_and_compatible_order_is_unknown` 断言了这一点 | 兼容端点在一页之内按原始键字节合并 Contents 与 CommonPrefixes（只是呈现，比较器仍为 `NoGlobalOrder`），或由 Explorer 把目录行放在页首；需 owner 裁决“顺序声明”与“呈现”的界线 |
| **C3** 识别吞吐与 I/O 放大 | P1（暂定，待网络卷测量） | 调整速率后，Local 识别 50 行仍需 250–600 ms（5–12 ms/行；500 行窗口约 2.5–6 s）；每行约 30 次以上目录打开（旧路径 1 次）。网络卷上每次打开是一次往返，256/s 的识别上限对应每秒最多约 7,700 次元数据往返，没有测（6.3）。6.5 之后未变化的文件不再每次校准重识别 | `application/recognition.rs` `recognize_next`（每个泵回合 1 个候选、1 个 blocking 任务、1 次 Patch/ACK），`root_handle.rs` `observed_candidate`/`HeldCandidate::open` 逐级从 Root 重开 | 同一父目录下的候选成批识别（一个 blocking 任务、复用已持有的父目录描述符），一批一个 Patch |
| **C4** 空闲成本 | P1（能耗） | 见 7.2（6.5 修复之前测得）：空闲 60 s 内 Local 1k 目录 2.2 s CPU/分钟、约 29 次中断唤醒/秒、12.8 万次目录打开/分钟（其中识别约 12.6 万次，已由 6.5 消除，未重测）；S3 仅泵本身 0.2 s CPU/分钟、约 29 次唤醒/秒；旧路径约 0。多窗口时按窗口叠加，未测 | `application.rs` `start()` 的 100 ms 兜底计时器（每回合还 spawn 一次 `recognize_next`）；`browser.rs` `schedule_next` 对已跟踪的 Local 视图仍按 5/15/60 s 校准；原 (c) 的 `projection.rs` 识别重置已拆出并修复（6.5） | (a) 核心给出最近的截止时间，泵睡到那时（或无工作时退避到 ≥1 s），并在 runner 的 terminal 消息已到而任务未退出时自唤醒一次（6.8 的 F8）；(b) FSEvents 正在跟踪时 Local 校准改为慢速兜底（建议 60/300/600 s，轮询模式保留 5/15/60 s），需代码区分跟踪状态；(c) 已修复（6.5） |
| **C5** S3 显式刷新与预取的请求量 | P2 | 大前缀首屏后预取 10 个额外 500 项页；显式刷新从头重列 5,500 项（11 次 LIST），旧路径刷新 1 次 50 键 LIST。一个对照场景新路径 22 次请求、旧路径 14 次 | `browser.rs` `observe` 对显式刷新排 `InitialEnumeration`（`deferred_refresh` 对 S3 显式刷新也是如此）；首个 Slice 被 S3 Driver 按整片预付（`driver/s3/mod.rs` 的 `reservation`，`retained_bytes` 32 MiB）收窄到 11 页 = 5,500 项，runner 不等 UI 推进就取完这 11 页 | 显式刷新只重列可见窗口（与 WP9 窗口校准同一机制），前向 Pass 在用户推进时再续；预取页数作为 D8 值（建议 2 页） |
| **C6** 无进展规则误伤脏重扫与速率拒绝 | P1（稳健性） | 6.4 的冻结根因：中断的脏重扫（`pass_progress <= progress_peak`）与速率拒绝（`Limit(Requests)`）都被计为无进展，`restart_attempts` 为 1 即 `ProgressLimited`，之后没有任何自动恢复；超过上限的大目录同样落入 `coverageLimited` 后不再校准（C1）。512 次/秒只消除了单个目录、常见名字长度下的触发条件：同一 Root 的目录共享这 512 次/秒，两个达到上限、持续变化的目录每秒需要 640 次补充，被拒 128 次（评审测试草稿，6.4）；子目录持续每秒 1,000 次写入时 2 次中 1 次仍冻结（7.1） | `reconcile.rs` `finished_slice`、`can_restart`；`policy.rs` `restart_attempts: 1` | 已完成过一次完整遍历的目录，其脏重扫不参与无进展计数，或以新的峰值重新计；速率拒绝按 `rate_interval` 退避重试，不改变 progress |
| **C7** SFTP/FTPS 一个 Slice 的实际可达量低于 D8 推导 | P3（WP13 输入） | `policy.rs` 的注释按“1M/500 = 2,000 批”推导一个 Slice 可覆盖 100 万项。实测 SFTP 一批是一个 READDIR 回复（OpenSSH 每次 100 个名字，1M 为 10,001 批），2,000 批在 20 万项处截断。生产中每个 READDIR 都按操作的类速率放行（visible 256/s、expanded 128/s），所以 2,000 批至少需要 7.8 s 或 15.6 s（评审 F12；harness 不限速，不能直接套用）；+100 ms RTT 时 45 s 墙钟在约 16.7 万项处先到；1M 列举的源字节 SFTP 154.5 MB、FTPS 155 MB（Pure-FTPd）/211 MB（ProFTPD），64 MiB 在约 43 万 / 32 万项处截断（第 9 节） | `policy.rs` 通用 `SliceLimits`（`batches: 2000`、`source_bytes: 64 MiB`）；`driver/sftp/operation.rs` 的批不跨 READDIR 回复 | 若要求一个 Slice 覆盖 1M：SFTP 把相邻回复合并成最多 500 项一批（或批数 ≥ 10,001、请求 ≥ 10,007），源字节 ≥ 256 MiB；否则把“一个 Slice 约 20 万（SFTP）/ 32–43 万（FTPS）项”记为实际上界。宜与 WP13 的有界索引一并裁决 |

### 6.8 评审中只记录、不在本分支修的项

- **F6**（共享限速窗口下的冻结）：见 6.4 的剩余风险与 C6，由切换前的修复包处理；评审的测试草稿不并入本分支。
- **F8**（唤醒修复的剩余缺口）：操作退役依赖 `join.is_finished()`（`browser.rs` 的退役检查），任务真正退出时没有唤醒。泵在 runner 发出 `Finished` 并通知之后、任务真正退出之前处理消息时，lease 仍为 running，随后排队的操作（例如 6.1 的重排 Pass、Advance）要等下一次唤醒或 100 ms 兜底。应用中通常会因随后的事件投递再次唤醒，影响有限。建议在 terminal 消息已到而 `join` 未结束时自唤醒一次，或让 terminal 消息本身足以退役、再单独回收 join；与 C4(a) 一起处理。
- **F13（已修复，PS-E `200a1de6`；含后续评审修正）**：历史上 `local_b31_idle_continuation_pays_beyond_watchers_until_last_owner` 在并行全量运行中偶发超时（remove_root 之后 5 s 内 FD 计费没有归零）：当时本分支 10 次中 3 次失败，main（`893bc680`）4 次中 1 次失败；单独运行本分支 6/6、评审 10/10 通过。PS-E 补齐 Root 退役后的通知、调度器付款释放后对原 Window 的通知，以及 Local 预算付款释放后对泵的通知。未实际释放的工作仍保留付款；非通知式 monitor 仍有原有 1 s 兜底。关闭后的泵只为退役 owner 保留兜底，仅剩任务付款时等待释放事件，全部结清后退出；并发检查期间退役计数保持可见。Local 同步测试采用受控时钟、显式泵/事件、自身付款基线和诊断看门狗，并保留默认真实 watcher 启动/拆除测试。此修复不把上述历史失败次数改写为性能改善数据，也不替代真实 FSEvents 或原生应用验收。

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
- **校准触发重新识别**（本表测于修复之前）：每次重新观察都新建 `BrowserEntry` 且识别重置为 Unknown，窗口内的行每 5 s 被重新识别一遍，识别器的打开/stat 占空闲 CPU 的主要部分（1k：1.9 s 对 0.27 s），Explorer 的格式标记与 Open 也随之消失再出现。评审后已修复（6.5）：未变化的文件保留识别结果；修复后的空闲成本没有重测，预计接近“不装识别器”一行。
- **驻留越多空转越贵**：1M 目录驻留 10,000 行时，即使没有任何 I/O，泵与核心每回合的工作也有 0.7–1.1 s CPU/分钟。
- **超过上限的目录显示 paused**：1M 目录首个 Pass 到上限后，下一次自动校准被 `can_restart` 拒绝，视图状态变为 `paused`（`limit`，`awaitCapacityOrScopeChange`），即使用户什么也没做（与 C1 同源）。
- 其余归入卡片 C4（及 C1）：新路径在空闲时持续耗电，旧路径不会。上表只有单个窗口；多个窗口时泵与校准按窗口叠加，没有测。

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

对照执行计划第 2 节补充（二）与 [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) 的 parity 规则：Local 与 S3 的可达条目都**没有少于**旧路径；排序上，S3 兼容端点的页内目录行位置（C2）属于“排序不如旧路径”，满足该规则的触发条件。协调者在评审后裁定（2026-11-01）：C2 是切换门槛，直接修 C2 本身，不因此触发 WP13。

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
- **按 D8 的生产 Slice 换算一遍能列多少**（45 s、4,096 请求、2,000 批、64 MiB 源字节、预读 4）：SFTP Driver 的一批就是一个 READDIR 回复（`driver/sftp/operation.rs` 不跨回复合并；OpenSSH 每次 100 个名字），所以 2,000 批上限在 **20 万项**处最先生效。到达时间：0 ms 时由类速率决定，每个 READDIR 都按操作的类放行，visible（256/s）至少 7.8 s、expanded（128/s）至少 15.6 s（harness 不限速时约 0.7 s，不能直接套用，评审 F12）；+25/+50 ms 时由往返决定，约 16/28 s。+100 ms 时 45 s 墙钟先到，约 **16.7 万项**。4,096 请求（约 41 万项）与 64 MiB 源字节（每项约 154.5 B，约 43 万项）都更晚。D8 注释按每批 500 项推导的“一个 Slice 覆盖 100 万项”对 SFTP 不成立（卡片 C7）。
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
| WP8：事件到 UI 的 p95 | < 1 s | 调整后 40 项 p95 37 ms、200 次/秒改写 p95 51 ms；4,000 项 p95 163–239 ms；子目录 1,000 次/秒写入 2 次中 1 次冻结；同一 Root 多个目录达到上限并持续变化时共享速率不够（6.4，未做场景测量） | 常规负载满足；持续高频写入与多目录共享速率下不满足（C6） |
| WP8：百万目录的内存上界 | 有界 | 物理占用峰值 14 MB、Rust 堆 6.7 MB（100k 与 1M 相同）；计费预留 74.9 MB | 满足，与 N 无关 |
| WP9：每轮请求数 ∝ 窗口数 | 不随目录规模增长 | 每轮 min(窗口数, 3)，扫完约等于窗口数，1k/100k/1M 完全相同 | 满足 |
| UI 窗口 | 默认 50 / 最大 500 | 两种窗口都用到；500 行快照按 4 个 128 行分段发送 | 保持 |
| 驻留 | 20,000 行 / 32 MiB | 计费 746–833 B/行（20,000 行约 16.7 MB），实测堆约 0.8–1.1 KB/行 | 保持，约 2 倍余量 |
| Local 扫描/可见可达 | 10,000 / ≥ 5,000 | 新路径可达 10,000（旧路径 5,000） | 保持；超过上限后的行为见 C1 |
| 原生批 | 500 / 8 MiB | S3 每页 500；Local 每次补充约 315 项 | 保持 |
| `background_recognition` | 16 次/秒 | 50 行识别 2.9–4.3 s | **已调为 256**（6.3）；远程账户不超过 visible（6.6）；网络卷上的放大未测 |
| `background_calibration` | 32 次/秒 | Local 重扫被速率截断后冻结 | **已调为 512**（6.4），只对 LocalVolume 超过 visible（6.6） |
| FSEvents 合并延迟 / 脏跟进 | 50 ms / 100 ms | 安静中位数 16 ms、p95 37 ms | 保持 |
| Local 周期校准 | 5/15/60 s（可见/展开/后台） | 已跟踪时仍每 5 s 全量重扫；修复前还触发重新识别（6.5 已修复）；空闲 1.9 s CPU/分钟（修复前） | 建议跟踪时改为 60/300/600 s（C4，需代码） |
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
| `scheduler.background_recognition.requests_per_interval` | 16 | 256 | 50 行识别：Local 4.34/3.29/3.20 s → 0.30/0.48/0.45 s（批次 3）；S3 2.9 s → 11 ms（唤醒修复后 10–69 ms） |
| `scheduler.background_calibration.requests_per_interval` | 32 | 512 | 4,000 项目录 36/40、40/40 未见 → 0/80；40 项改写负载 p95 336–443 ms → 51 ms；子目录高频写一次 p95 685 ms → 50 ms（另一次仍冻结，C6） |

评审后（6.6）这两个值只对 LocalVolume 超过 visible：远程账户在两个后台类上不超过 visible（256），WebView 的非手势 Observe 也不能选后台类。

建议但未改（需要代码或裁决）：Local 跟踪时的校准节奏 60/300/600 s（C4）；泵空闲时按截止时间睡眠（C4）；S3 首个 Slice 的预取页数 2（C5）；显式刷新绕过 `limited_scope_requalification_interval`（C1）；SFTP/FTPS 一个 Slice 的批数与源字节上界（C7；若要覆盖 1M，SFTP 批数 ≥ 10,001 或合并回复、源字节 ≥ 256 MiB）。SFTP 预读保持 4（+25–100 ms 下改为 8 可把全遍历时间减半，内存不变，但服务端并发翻倍，需 owner 裁决）。其余 D8 值保持。

## 12. 切换默认路径的性能条件：逐条判断

| 条件 | 结论 | 说明 |
| --- | --- | --- |
| Local 首屏与常见操作不劣于可用水平 | **满足** | 首屏 4.1–5.4 ms、翻页约 2.5–2.8 ms、展开约 5.6–6.5 ms（6.1 修复后，批次 3），都低于一帧；比旧路径慢几毫秒 |
| Local 展开 parity | **满足（本分支修复后）** | 修复前每次首次展开都停在 ContinuationInvalid |
| Local 刷新 parity | **不满足** | 超过 10,000 项的目录刷新被拒绝 10 分钟（C1） |
| Open 之前的识别 | **基本满足（调整后）** | 50 行 0.30–0.48 s（旧路径约 2 ms）；C3 可进一步改善，网络卷未测（暂按 P1） |
| 重新观察后保留识别（格式图标与 Open） | **满足（本分支修复后）** | 修复前每次校准都把未变化文件的识别重置为 Unknown（6.5，原 C4(c)） |
| WP8 事件到 UI p95 < 1 s | **常规满足，高负载不满足** | 子目录持续 1,000 次/秒写入时可能永久冻结；同一 Root 多个目录达到上限并持续变化时同样可能冻结（C6，6.4） |
| WP8 百万目录内存上界 | **满足** | 14 MB 物理占用，与 N 无关 |
| 空闲能耗 | **不满足（相对旧路径）** | 约 29 次唤醒/秒、0.2–1.9 s CPU/分钟；旧路径为 0（C4） |
| S3 首屏 | **满足（本分支修复后）** | 与旧路径持平；修复前偶发 +100 ms |
| S3 翻页/展开/刷新 | **满足，有代价** | 翻页约 2 ms、展开 7–27 ms；刷新与预取的请求多于旧路径（C5） |
| WP9 每轮请求 ∝ 窗口数 | **满足** | 与目录规模无关 |
| 大目录可达范围 | **满足（不倒退）** | Local 5,000 → 10,000；S3 20,000 → 全部 |
| 显示顺序 | **S3 兼容端点部分倒退，属切换门槛** | 页内目录行位置（C2）；按 ADR-0243 的 parity 规则是切换门槛，协调者裁定直接修 C2、不触发 WP13；Local 两者同为未排序 |
| 网络卷与多窗口 | **未测** | Local Root 在 SMB/NFS 上的识别放大（C3）与多窗口空闲成本（C4）都没有测量 |
| SFTP/FTPS 高延迟链路（不属于本次切换） | **Driver 层可用** | 首批 0.3–1.8 s（+25–100 ms）；1M 全遍历 SFTP 41–269 s、FTPS 3–34 s；一个 Slice 约 20 万 / 32–43 万项（C7）；应用层未测 |

**总体**：单窗口、本地 SSD、常规负载下，测量指标达标：首屏、翻页、展开、内存、WP8 的 p95 与 WP9 的请求缩放都满足目标。这些指标达标，不等于可以切换：
- C1（大目录刷新被拒）、C4（空闲能耗）、C6（高频写入与多目录共享速率下的冻结）是切换前必须修的 P1。
- C2（S3 兼容端点页内顺序）是切换门槛，协调者裁定直接修 C2，不触发 WP13。
- C3 在网络卷上的影响未测，暂按 P1。
- 本分支已修复 6.1、6.2、6.5，并调整了 6.3、6.4，且按 6.6 限定了作用范围。
- 网络卷、多窗口、WebView 渲染与原生验收仍须另测。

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
# --keep-image 保留 prisena-sftp-spike:openssh-10.3p1 镜像，下面 FTPS 的 tc sidecar 要用它
cd spikes/storage-browser-sftp && SB_LIST_NETEM_MS="0 25 50 100" SB_LIST_DIRS=d1m SB_LIST_READAHEADS="4 8" SB_LIST_WALL_SECONDS=400 ./run.sh --driver --only list --keep-image
# FTPS：100k/1M、注入 RTT（BIN 为 `cargo test -p prisena-core --locked --release --no-run` 打印的测试二进制）
cd ../storage-browser-ftp && python3 -I harness/run.py up && mkdir -p ../../target/wpp-checks/ftp-rtt
for rtt in 0 25 50 100; do for server in pure-ftpd-raised proftpd; do
  c=prisena-ftp-spike-$server
  [ $rtt = 0 ] || docker run --rm --net=container:$c --cap-add NET_ADMIN \
    --entrypoint tc prisena-sftp-spike:openssh-10.3p1 qdisc add dev eth0 root netem delay ${rtt}ms
  for path in /n100k /n1m; do
    PRISENA_FTP_HARNESS_CONFIG=$PWD/work/config.json \
    PRISENA_FTP_HARNESS_OUT=$PWD/../../target/wpp-checks/ftp-rtt/$server-${path#/}-rtt$rtt.json \
    PRISENA_FTP_HARNESS_SERVER=$server PRISENA_FTP_HARNESS_PATH=$path \
    /usr/bin/time -l "$BIN" --ignored --exact workspace_browser::driver::ftp::harness::container_perf_pass --test-threads=1
  done
  [ $rtt = 0 ] || docker run --rm --net=container:$c --cap-add NET_ADMIN \
    --entrypoint tc prisena-sftp-spike:openssh-10.3p1 qdisc del dev eth0 root
done; done
python3 -I harness/run.py down
```

上面的 FTPS 循环就是本 worktree 未提交的 `target/wpp-checks/ftp-rtt.sh`。`run.sh` 退出时默认删除 SFTP 镜像，所以 SFTP 一步要带 `--keep-image`（或单独 `docker build`），否则 FTPS 的 sidecar 找不到镜像（评审 F10）。

环境变量：`PRISENA_WPP_SIZES`、`PRISENA_WPP_RUNS`、`PRISENA_WPP_IDLE_SECONDS`、`PRISENA_WPP_S3_KEYS`、`PRISENA_WPP_SCENARIOS`。诊断：`wpp_fsevents_probe_diagnosis`、`wpp_fsevents_sequence_diagnosis`。测完删除 `target/wpp-checks/fixtures.noindex/`（百万项目录）。

## 14. D9 trigger data：准备台账（2026-11-02）

本节保留 WP13-M 的**补测准备**；§14.6 单列 2026-11-03 已执行的两个有限
S3 轮次。不把第 1–13 节的 2026-10-31/11-01 结果改标为当前测量。准备基线为 `37c02a68494effba7a1f0c058ca4c102e5a41cf5`
（WP13-0；其父为 `3ed9f77c`）。该基线已包含 PS-A `facb3b69`、PS-B
`95d4f866`、PS-C `07d611ff` 与 PS-E `1204e6f7`。这些源码修复不构成新的
release 性能证据；本准备分支没有运行 Cargo、容器、fixture 或原生 UI。

### 14.1 已有证据与真正缺口

| WP13-M 输入 | 可保留的既有证据 | 最小补测或限制 |
| --- | --- | --- |
| 生产策略下 S3 1M 前向推进、慢翻页请求数 | §8.1 的 loopback S3-compatible 完整推进：1,000,001 项（含 `dir/`）、2,001 次 LIST；§8.2 无推进预取 5,500 项；§5.2 是另一核心层、合成通用桶声明的窗口缩放 | PS-A/B/C/E 后复跑现有 `wpp_reach`；快推进、每次推进额外等 250 ms、首屏后 5 s 不推进分别记录；不能把兼容端点 fixture 称作 AWS 验收。对通用桶的合成声明继续用 `wpp_s3_core_forward_reach`，保持证据分开。 |
| Local 1M bulk 全遍历耗时／字节 | §8.2 原始 DirectoryStream 全遍历 5.6 s、物理占用 3.3 MB；生产 Browser 仍只扫描 10k | 复用 `traverse_child`，新增累计 `DirectoryStream::refill()` 实际返回字节。这个测试直接读取固定 32 KiB bulk 流，不经 Browser、不保留全部行；不能当作放宽到 1M 的 Browser 策略或其遍历／内存测量。若需要完整 Driver+核心的测试专用 1M 策略，须另记有限实验，生产 `scan_entries` 不变。 |
| 两种 APFS 的 `ATTR_DIR_ENTRYCOUNT` 可用性／准确性 | 协调者在 2026-11-02 已执行的三次 SDK 探针，见 14.2 | 此有限 count 检查可以复用；不是 Browser 可达性、时延、并发目录一致性或 UI 验收。 |
| SFTP/FTPS 1M，RTT 25/50/100 ms | §9.1/9.2 已有真实 Driver 全遍历；SFTP 放宽到 400 s，FTPS 放宽到 300 s，不能称为生产 Slice | 旧完整遍历保留原来源。生产 45 s／4,096 请求／2,000 批／64 MiB 的截断量仍只有 §9 推算，需在既有 harness 上补一个生产 Slice 模式并实际跑；见 14.4。 |
| 20k 驻留时 B/row | §8.1/8.2 的 `Projection::bytes()/rows`：S3 746–833 B/row；进程堆含解析、预取及测试判重集合 | 复跑 `wpp_reach`，只在 `resident_rows == 20_000` 的记录中计算计费 B/row。它是实际投影计费量，不是每行物理内存；Rust heap/footprint 单列，禁止把百万已见名字的 HashSet 除以 20k 当作行大小。 |
| owner 在 ≥100k Local＋一个远程来源看覆盖披露 | 已备的 Local 100k 空文件目录只证明 fixture 存在 | 仍待人类在原生应用中观察并反馈来源、规模、所需能力和是否阻碍工作流；工具／Mock 不能代答 T1。 |

§8.2 第 2 项旧文字从内存估算直接推到“有界磁盘索引”，不是当前决策。
现行 [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)
先评估按需前向／流式查询，再考虑有配额的内存索引；磁盘另需 T5、已有 WP13-C
与新 ADR。当前尚无新的 T1 人类需求记录，本台账不为 WP13-A–D 发出 go，亦不因
“把所有任务做完”而无条件建索引。最终 go/no-go 由协调者在 #912 记录并附实际证据。

### 14.2 已执行的有限 APFS count 记录

独立工具及去除临时路径的记录位于
[`spikes/storage-browser-entry-count/`](../../spikes/storage-browser-entry-count/README.md)。
协调者以 SDK `getattrlist(ATTR_DIR_ENTRYCOUNT, FSOPT_NOFOLLOW)` 与稳定合成目录的
`os.listdir` 对照：macOS 27.0.1 arm64；普通 APFS 100,000 对 100,000；区分大小写
APFS 9 对 9、10,001 对 10,001；三次 status/errno 均为 0、返回长度均为 8。
源／二进制 SHA-256 保留在该目录的 JSON；源文件原样复制，没有在本分支重跑。
它不授权把估算／返回 count 变成 Browser 的完整性或来源权限。

### 14.3 PS-A／PS-C 后的最小 release 复跑

只扩展现有 ignored `wpp/reach.rs`：可筛选 Local/S3、旧/新路径，给新路径 consumer
设置初始停留、推进间隔和最多 Advance 次数；记录首个 Advance 前的真实 status、
resident rows/bytes 与截至采样时的 LIST 数，另记录合成响应体字节。ACK 与生产策略
不变。`PRISENA_WPP_ADVANCE_LIMIT=0` 是故意不推进，结果标为 consumer stop，不能
宣称遍历穷尽。固定初始停留只是一段观察时间，`before_advance.running` 非零时不能
称为预取已稳定。默认 4,000 次 Advance 是测量器保护上限，命中后须保留 incomplete。

协调者先分配唯一共享 target 的 Cargo 时段及 fixture 时段；HD12 持有 target 时
不运行以下命令，不创建第二个 target 来绕过租约。下列均为**待执行命令**，继承协调者
已经设置的 `CARGO_TARGET_DIR`／jobs 限额；日志与本测试自有 fixture 位于 worktree 的
`target/wpp-checks/`，不等于另建 Cargo target。先记录准确 commit、脏源码 manifest、
test binary hash、profile/feature、机器负载与结果文件；失败和未到尾的结果也保留。

```sh
# 复用 Local/S3 reach、Local raw bulk 和 20k 投影计费；默认快推进。
PRISENA_WPP_SIZES=100000,1000000 cargo test -p prisena-core --locked --release \
  --features storage-browser-measurements wpp_reach -- --ignored --nocapture --test-threads=1

# S3-compatible 1M：首屏后等待 5 s，随后每次 Advance 额外停 250 ms。
PRISENA_WPP_SIZES=1000000 PRISENA_WPP_REACH_SOURCE=s3 PRISENA_WPP_REACH_MODE=new \
  PRISENA_WPP_INITIAL_PAUSE_MS=5000 PRISENA_WPP_PAGE_DELAY_MS=250 \
  cargo test -p prisena-core --locked --release --features storage-browser-measurements \
  wpp_reach -- --ignored --nocapture --test-threads=1

# 同一策略只观察自动预取；不发 Advance。
PRISENA_WPP_SIZES=1000000 PRISENA_WPP_REACH_SOURCE=s3 PRISENA_WPP_REACH_MODE=new \
  PRISENA_WPP_INITIAL_PAUSE_MS=5000 PRISENA_WPP_ADVANCE_LIMIT=0 \
  cargo test -p prisena-core --locked --release --features storage-browser-measurements \
  wpp_reach -- --ignored --nocapture --test-threads=1
```

`PRISENA_WPP_REACH_SOURCE` 为 `all`（默认）／`local`／`s3`，
`PRISENA_WPP_REACH_MODE` 为 `all`（默认）／`legacy`／`new`；三个 cadence 参数只作用于
新路径 consumer。Local 分支仍带一次 raw bulk 遍历。`before_first_advance_sample`
按 fake 服务生成响应的时间归属，并非真实 AWS 请求或网络包数。

以下原有入口无需新测量器，按修复的影响范围串行复跑，至少三轮（对照交替顺序）；
1M reach 一轮先确认计数与结束，再由协调者决定是否需要时延重复：

| 改动影响 | 现成命令／参数 | 必须重新核对 |
| --- | --- | --- |
| PS-A C1、PS-C C3 | `PRISENA_WPP_RUNS=3 cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_compare_local -- --ignored --nocapture --test-threads=1` | 1k/100k/1M 首屏、50 行识别、打开/stat、显式刷新、展开。已有网络卷空白仍不由本地 APFS 结果覆盖。 |
| PS-A 泵与刷新、PS-B 页内顺序 | 同上把 filter 换成 `wpp_compare_s3`；另运行 `wpp_reach` | 请求数、目录行位置与跨页无全局序声明；不能沿用旧 11 次预取作为新结论。 |
| PS-A C4、PS-C 识别、PS-E 退役 | `PRISENA_WPP_IDLE_SECONDS=60 cargo test -p prisena-core --locked --release --features storage-browser-measurements wpp_idle -- --ignored --nocapture --test-threads=1` | 新旧 Local 1k/1M、S3、空进程基线的 CPU／wakeups／实际 I/O；单窗口不外推多窗口。 |
| PS-A C6／F8、PS-E 通知 | `cargo test -p prisena-core --locked --release wpp_fsevents_latency -- --ignored --nocapture --test-threads=1` | 不带计数 allocator；保留 subtree 高频写与 4k 场景的失败数及 p95，不把 20k 超扫描范围当实时保证。 |
| S3 有序声明的核心补证 | `cargo test -p prisena-core --locked --release wpp_s3_core -- --ignored --nocapture --test-threads=1` | 生产 Slice 计数／窗口缩放；它是合成声明核心证据，另于应用层兼容端点。 |

### 14.4 后续时段与 ownership

SFTP/FTPS 的现有 harness、run 脚本和 fixture 当前归 WP14-4 冻结变更持有；本准备
分支不修改或复制它们。WP14-4 提交并 rebase 后，串行复用
`driver/sftp/harness.rs::harness_list` 与 `driver/ftp/harness.rs::container_perf_pass`：
增加明确选项，取 `BrowserPolicy::proposed_v1` 的真实 Slice 和 500 项 batch 上限，
保留当前宽限完整遍历模式，输出实际限额、终态轴、达到项数、请求／字节、首批／总耗时
与真实清理结果。不能把只换 Slice 的宽松 TestAuthority 当作生产 scheduler；若暂时
未接类速率，记录必须标明“生产 Slice 限额、无应用类限速”的 Driver 上界，需生产
调度器实跑才能关闭该部分缺口。不得修改生产 D8、扩大凭证／cleanup 许可或重写 harness。

协调者独占容器与 netem：在已有 1M fixture 上跑预读 4、RTT 25/50/100 的生产 Slice
截断；只有传输源码／cohort 已变化或旧原始日志不可追溯时，才重新跑 §13 的宽限完整
遍历矩阵（不重复预读 8 比较）。先核镜像／服务版本、netem 实际状态和具体 source，
结果保留完整遍历与生产限额两个身份。WP14-4 的小目录布局证据不能替代百万目录。

owner 原生检查仍单列：Local 与一个已准入远程来源各 ≥100k 项，记录来源／规模、
可见覆盖文案、推进／回看结果、希望完成的具体操作，以及披露是否妨碍该操作。
已有 Local 100k 空文件 fixture 尚未被视为此项通过；远程 fixture、工具运行和人类
反馈均待协调者安排。该反馈才是 T1 输入，测试计数不替人类作决定。


### 14.5 补测入口已准备，数据仍待执行（2026-11-03）

五文件准备检查点 `3593726a6ed8a55247e3518720b6e75e2d768338` 已保存；
无冲突移到 WP14 的 `b7d320af9f80e3c2ea80e19960f410ec3dbef739` 后为
`3ce70ae6a1ca5d82daeecafa0e44e25e1c6db91d`。WP14 的 marker、协议计数、
cleanup 失败处理与原始结果均保留。新增入口截至此记录只做源码／离线脚本检查；
Cargo 编译、真实目录、netem、远程测量与 native 尚未执行，不能用它们刷新上表结论。

- `wpp_local_extended_scan`：真实 Local Driver + Core，只把该实验实例的
  `LocalLimits.scan_entries` 改为 1,000,000；Browser 的 Slice、resident、
  IPC、scheduler 与速率值全部保留生产值。直接使用 native Core consumer，
  不启动 ApplicationBrowser 安装、FSEvents、Channel 或 WebView。记录实际终态、
  观察项数、500 行推进次数、projection 计费、独立 Driver 付款、实际本地调用与
  隔离进程堆／物理峰值。如果先触达其他限额，记录该限额；上调 scan 本身不保证
  遍历到尾。§14.3 的 raw DirectoryStream 完整遍历与实际 bulk 字节另列，
  不把它与 Core 实验或内存估计合并。
- SFTP：`SB_LIST_MODE=production-slice` 只允许 `--driver --only list`；
  Slice 与 cleanup 直接取 `BrowserPolicy::proposed_v1`，protocol 收窄到同一
  policy，read-ahead 默认 4，批量上限保持 500。既有 `complete` 模式仍是宽限
  完整遍历。服务端出口 netem 必须应用成功并实际读回；清除失败会使整轮失败。
- FTPS：`PRISENA_FTP_HARNESS_PERF_MODE=production-slice` 同样使用实际 Slice、
  protocol、cleanup 与 500 行批量。`slice-all` 在 raised Pure-FTPd 和
  ProFTPD 的 1M fixture 上分别注入服务端出口 25／50／100 ms，逐次隔离进程；
  它使用已缓存 SFTP 镜像中的 `tc`，显式 `--pull=never`，只进入自有 fixture
  的 network namespace。每轮保留 qdisc 读回、typed 终态、请求／字节、RSS、
  actual-exit 余量与 sockets；未知状态、失败、netem 清除异常均不能算通过。
  最后复用 WP14 已审查的 `down`，容器／卷／临时凭据清理失败保留非零退出。

两个远程入口均使用原有 TestAuthority，**没有应用 scheduler／类速率和 resident
projection**，其身份是“生产 Slice／protocol／cleanup 限额下的 Driver 上界”。
这些结果不能冒充应用端 production scheduler 或 UI；§9.3 的应用层测量缺口仍单列。
服务端出口 delay 是注入参数，保留实际 qdisc；它不是端到端 RTT 的独立测量。
旧的宽限完整遍历只在传输或 cohort 已变化、或旧日志无法追溯时复跑。

以下命令继续要求协调者的唯一 Cargo／quiet fixture 租约，尚未执行：

```sh
# 同一 release Core 二进制，有限 Local Driver/Core 实验。
cargo test -p prisena-core --locked --release --features storage-browser-measurements \
  wpp_local_extended_scan -- --ignored --nocapture --test-threads=1

# SFTP：1M、read-ahead 4、三种服务端出口延迟；清理保留 WP14 语义。
SB_LIST_MODE=production-slice SB_LIST_NETEM_MS="25 50 100" \
  ./spikes/storage-browser-sftp/run.sh --driver --only list --keep-image \
  --results /private/tmp/prisena-wp13m-sftp-production-slice

# FTPS：同一有限 production-Slice cohort，自带 up/netem/down。
python3 -I -B spikes/storage-browser-ftp/harness/run.py slice-all \
  --record /private/tmp/prisena-wp13m-ftps-production-slice.json
```

最小代码门：Core 全部普通单元测试；Core all-targets strict Clippy 同时包含
`storage-browser-measurements`；workspace fmt；shell 语法与全部 mocked Python
orchestration 测试；两个 Driver 单元测试及新有限容器轮次。先记录最终源码 SHA、
manifest、实际 Core／spike 二进制 SHA 与 release/feature，再开始 quiet 测量。
出现代码修复后，对受影响的入口重新编译并重新绑定 source；不得把旧二进制结果
改标为新 SHA。T1 owner 对 ≥100k Local 和远程目录的实际反馈仍未知，当前没有
WP13-A–D 的 go；后续判定仍由协调者在 #912 留下有数据链接的记录。


### 14.6 首批有限 S3 release 结果（2026-11-03）

这两轮在 `ce45479d02be111443dc89c75da2059d6da23e8e`（生产组合基线
`d78db649`）上实际执行，各一次，使用同一个 `storage-browser-measurements`
release Core test binary：SHA-256
`7f932b7ca9cc225bc7cc983eb22a088b97c64125adcd02140920f1d0247a5a8a`，
53,720,176 B，opt-level 3、debug assertions 关闭。原命令、完整原始 JSONL 内容、
原文件／stdout SHA、负载、参数与终态保存在
[有限 S3 记录](storage-browser-wp13m-s3-reach-20261103.json)。
这是 Core 应用适配器＋测试 Channel-shaped consumer 的 loopback S3-compatible
组件观测，不是 Tauri/WebView、AWS 或 owner native 验收。

协调者逐段授予独占 agent／编译时段；每轮 compiler 前检、运行采样和后检均为 0。
Native App 与既有 owner HDFS/S3/SFTP/FTPS fixture 继续存在，因此不宣称全 OS
空闲。未运行 Cargo、Local fixture、Docker、新外部端点或 1M；WPP 自建临时
loopback，不触碰 Native S3 的 19084 端口。生产 SourcePolicy 与数值没有变化。

| 单次轮次／路径 | 可达唯一项／窗口 | LIST 数／生成 XML body B | reach 内层 elapsed | child 总 wall／CPU |
| --- | --- | --- | --- | --- |
| 100k keys＋1 Prefix，旧 | 20,000／40，truncated，未到尾 | 40／4,268,141 | 32.977 ms | 171.998 ms／115.432 ms |
| 同一 100k，初始停留 5 s 后快推进，新 | 100,001／201，ServerReported 到尾 | 201／21,348,223 | 73,912.899 ms | 73,921.870 ms／66,157.420 ms |
| 10k keys＋1 Prefix，旧 | 10,001／21，到尾 | 21／2,134,350 | 16.662 ms | 152.194 ms／98.473 ms |
| 同一 10k，初始停留 0、新 | 10,001／21，ServerReported 到尾 | 21／2,135,022 | 3,940.987 ms | 3,943.579 ms／942.324 ms |

两轮新路径的 page delay 都为 0、Advance 上限 4,000；实际分别推进 200／20 次，
均未命中 consumer 上限。100k 首个 Advance 前的 5 s 样本为 11 次 LIST、
5,500 observed／resident、4,563,821 计费 B、running 0；当时仍是
`Partial(Entries, restartRequired=false)`、`Available`。最终驻留 20,000 行，
projection 计费 16,622,004 B，即 **831.1002 计费 B/row**；child max RSS
53,510,144 B、Rust requested heap peak 22,000,840 B。堆包含测试判重集合与复制，
不能把其总量除以 20k 叫作物理行大小。

10k 的零停留样本为 3 次 LIST、observed 1,000、Core resident 1,500、running 1；
这些采样来自分开的时间戳／feed／Core 锁，**不是同一原子快照**。最终驻留 10,001、
projection 计费 8,299,834 B；child max RSS 38,502,400 B。生成 XML body 计数
不是 HTTP headers/TCP wire 字节或独立 client-admitted source-byte 账本。

100k 的旧／新工作量不同，不能由该 pair 直接得出性能回退或 Native UI 问题。
10k 虽然两边都消费 10,001 项、各 21 次 LIST，仍只有一次组件观测；其新路径
`stalled_waits=1`，既有 harness 在 Next 为空后先等最多 3 s，再检查 idle
（`wpp/reach.rs:199–210`）。该 consumer 等待计入 elapsed，不能全叫作生产延迟，
也不减去它生成另一组“修正成绩”。CPU 值独立保留；**尚无 CPU 栈／计数归因**。

首次非空窗口延迟未单独输出。新路径 raw 的 `directory_positions=[]` 来自测量
consumer 只把 `Directory` 计入，而 S3 `Prefix` 是另一个 kind；它不能解释为
Prefix 丢失。两轮已消费名称的窗口内／跨窗口比较均报告有序，这也不升级 compatible
端点的来源资格或成为整目录快照保证。

进程清理证据仅为 test parent 已实际 wait／退出、采样到的家族 PID 随后均消失。
**Browser account-zero、FakeBucket 显式 task join／计数归零均未观测**，不以进程
退出补造这些结论。更大的目录、慢 consumer、Local／远程容器／RTT、owner T1
反馈，以及后续 CPU 栈采样仍另待协调者安排；本记录不关闭 WP13-M／WP-P，不发出
索引 go，也不改默认路径。先对现有 100k new 路径采样，再判断 resident 线性处理、
publish/delivery、测量 consumer 或计数 allocator 的相对份额，不凭源码复杂度改生产逻辑。
