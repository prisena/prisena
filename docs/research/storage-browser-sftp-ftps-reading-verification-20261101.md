# SFTP/FTPS 捕获副本读取：WP12 验证记录

日期：2026-11-01（WP12 各卡合入）；本记录在 main `1204e6f7` 上汇总。状态：**WP12 已在 opt-in Storage Browser 路径（`PRISENA_STORAGE_BROWSER=1`）实现，owner 原生验收尚未执行**。本文汇总设计正确性、协议库证明与性能证据，并如实列出未测项；它不是原生应用验收，也不授权在默认路径上开放 SFTP/FTPS。

- **决定**：[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)（owner 2026-10-31 授权委托下由协调者采纳）。设计、失败表、验收场景 B-R1…B-R30 与实测项 M1…M6 见 [WP12 研究文档](storage-browser-sftp-ftps-reading-20261031.md)第 6、9、10、11 节。
- **现行文档**：[ARCHITECTURE 的 Captured copies](../ARCHITECTURE.md#captured-copies-wp12)、[插件指南的来源规则](../PLUGINS.md#bounds-and-authority)、[SFTP](../SFTP_CONNECTIONS.md#opening-files) 与 [FTPS](../FTPS_CONNECTIONS.md#opening-files) 的 “Opening files”、[凭证 vault](../CREDENTIAL_VAULT.md#sftpftps-open-copy-credential-use--implemented-native-acceptance-pending)、[SECURITY](../../SECURITY.md#sftpftps-captured-copies-adr-0242)。
- **原生验收清单**：[LOCAL_ACCEPTANCE 的 SFTP/FTPS Open Copy 一节](../LOCAL_ACCEPTANCE.md#sftpftps-open-copy-wp12--owner-smoke-pending)。执行之后才有原生证据；M4 的第一批数字也来自那里的第 11 步。
- **证据类别**：【设计正确性】单元测试与进程内命令测试；【协议库证明】容器 harness 对真实服务端；【性能】fixture 测量与 harness 吞吐；【原生验收】无。Browser Mock 只证明展示。各类证据不能互相替代。
- **本卡没有运行任何构建或测试**：下文的测试数字来自各 PR 描述（实现者或协调者在沙箱外运行），harness 数字来自已入库的结果文件；提交绑定由本卡用 `git` 核对。
- **文档复核（2026-11-02）**：对照 `1204e6f7` 的存储配额、传输、Host 编排与 UI，核对文档相对链接、验收命令引用的脚本/测试与 fixture 生成路径，并重新验证 FTPS 的 65 个源哈希。验收启动统一使用隔离的 owner-session profile；并发额度准确表述为每个 credential Binding 一份。没有新增构建、容器或原生运行证据。

## 1. 合入与交付

| 卡片 | PR | 合入提交 | 交付 | PR 记录的验证 |
| --- | --- | --- | --- | --- |
| WP12a0 | [#940](https://github.com/prisena/prisena/pull/940) | `c7fc3891` | 捕获内核接缝：`CaptureRequest`/`CaptureLimits`、按偏移写入并按序哈希的 `CaptureSink`（64 MiB 复核由内核强制）、每次捕获恰好记一次尝试的 `CaptureAuthority`、24 个失败码、SFTP/FTPS 形状的 fake transport | rebase 前 workspace 3,972 通过；rebase 到 `3c24650c` 后 `captured_copy` 68 通过 |
| WP12b | [#942](https://github.com/prisena/prisena/pull/942) | `7b7c5bfc` | SFTP `CaptureTransport`：专用连接、`LSTAT`→`OPEN`→`FSTAT`、32 × 32 KiB 流水线 `READ`、每 64 MiB `FSTAT`、`READ@size` 为 EOF、双向 rekey 预算；44 个脚本服务端测试 | workspace 4,021 通过；harness 22/22（第 2.1 节） |
| WP12a 阶段 2 | [#944](https://github.com/prisena/prisena/pull/944) | `b903da12` | 0700 副本目录、写入前 unlink 的 0600 副本、配额与可用空间下限、2 线程捕获运行时、文件写队列 | `e5536ba9` 上 workspace 4,060 通过；rebase 后 `captured_copy` 107 通过 |
| WP12c | [#947](https://github.com/prisena/prisena/pull/947) | `9436aa55` | FTPS `CaptureTransport`：`TYPE I`、`MLST`/`SIZE`、仅 EPSV 的一条数据连接、`RETR` 不发 `REST`、`close_notify`+226/250、ABOR/NOOP/QUIT 清理 | workspace 4,139 通过；harness 17/17（第 2.2 节） |
| WP12d | [#948](https://github.com/prisena/prisena/pull/948) | `091a04bc` | 私有 `captured_copy` 来源 scope、`CapturedCopyDelivery` 与交付 fence、Worker 端只读无名描述符准入、声明 schema v11 的 `capturedCopy` | workspace 4,177 通过；`default-worker:check` 11 组通过 |
| WP12f0 | [#953](https://github.com/prisena/prisena/pull/953) | `776abb27` | WebView wire：`fileOpen`、`copy` 同意、`copyingSource`、`OpenCopyFailureCode` | workspace 4,220 通过；`bun test` 2,715 通过、2 失败（main 上已有的 Delta fixture 失败） |
| WP12e | [#954](https://github.com/prisena/prisena/pull/954) | `8d1823b1` | Parquet 声明 `capturedCopy`，副本 Session 读本地描述符；“Copy · SFTP/FTPS” 标签；M1 测量 | workspace 4,223 通过；`bun test` 2,716 通过、2 失败（同上） |
| WP12f | [#959](https://github.com/prisena/prisena/pull/959) | `bc3838f1` | Host Open Copy 编排：预提交阶段、撤销与停止、交付前复核、Copy Again、配额释放队列、typed `sourceAccess` | workspace 4,364 通过；两套 harness 在 `c8df16a4` 上重跑退出码 0（结果未入库） |
| WP12g | [#960](https://github.com/prisena/prisena/pull/960) | `71feab84` | Explorer 的 Open Copy、Opening Tab 进度、副本标签、Copy Again、失败文案、Browser Mock 场景 | `bun test` 2,757 通过、2 失败（同上）；Browser Mock 展示 smoke |

WP12f 的重跑提交 `c8df16a4` 与合入提交 `bc3838f1` 在 `workspace_browser/driver/` 与 `captured_copy/` 下没有差异（`git diff --stat` 为空）；那次重跑只有 PR 描述记录，没有结果文件。

## 2. 协议库证明

### 2.1 SFTP：OpenSSH 10.3p1

- **结果文件**：[`spikes/storage-browser-sftp/results/driver-wp12b-capture-r2/`](../../spikes/storage-browser-sftp/results/driver-wp12b-capture-r2/)（评审修复后的最终一轮）；评审前的一轮在 [`driver-wp12b-capture/`](../../spikes/storage-browser-sftp/results/driver-wp12b-capture/)（`driverCommit` `08a3dcb3`）。
- **绑定**：r2 的 `environment.json` 记录 `driverCommit` `8acf14b2`、`driverUncommittedPaths` 0，2026-11-01T03:38:11Z，macOS 27.0.1 arm64，Docker 29.3.1，rustc 1.98.1，镜像 `prisena-sftp-spike:openssh-10.3p1`。`8acf14b2` 是 #942 的分支提交；它与合入提交 `7b7c5bfc` 的差异只有这些结果文件本身和无关的 HD-8 spike，`crates/` 与 `src-tauri/` 完全相同。之后 WP12f 改动了这些路径，所以本记录不覆盖 WP12f 之后的 SFTP 传输代码（WP12f 的重跑见第 1 节）。
- **方法**：`spikes/storage-browser-sftp/run.sh --driver --only capture`。这一轮的 sink 是 WP12a0 的内存 sink（文件 store 在 #944 才合入），所以记录里的峰值 RSS 包含整份副本，不代表最终设计。
- **结果**：22/22（21 个 `capture-*` 场景加 baseline），每个记录 `passed: true`，全部语义检查通过。

| 场景 | 验收 ID | r2 结果 |
| --- | --- | --- |
| `capture-ok` | B-R1、B-R6、B-R17 | 96 MiB 文件的 SHA-256 等于服务端 `sha256sum`；精确长度，64 MiB 处一次复核；一次连接尝试；32 个 32 KiB `READ` 在途，回复在窗口与 channel 队列内；`CLOSE` 返回 OK，channel 先 EOF 后退役；目录、指向目录的 symlink、悬空 symlink 在 `OPEN` 前以 `captureNotRegularFile` 拒绝；5 字节文件精确复制；host key 变化在认证前以 `trustChanged` 停止（12/12 项检查） |
| `capture-change-append`、`-truncate`、`-touch`、`-rename` | B-R3 | 复制 16 MiB 后改动文件：都以 `sourceChangedDuringCapture` 失败，没有副本 |
| `capture-change-rewrite-restore` | B-R4 | 同大小原地改写并恢复 mtime：未被检测，按 ADR-0242 第 5 项如实记为观察性证据的局限 |
| `capture-cancel-slow` | B-R12 | 25 ms netem 下复制 8 MiB 后停止：收齐所有迟到回复，`CLOSE` OK，先 EOF 后退役 |
| `capture-cancel-stalled` | B-R12 | 会话的 sftp-server 被停止：没有 `CLOSE` 的 STATUS，已发 EOF，不强制 `CLOSE`，在清理宽限内结算（7.2 s） |
| `capture-rekey` | B-R22 | 第四个 sshd（`RekeyLimit 1M`）在 1 MiB 后发起 rekey：捕获以 `protocol` 失败，没有副本，之后不再发送 |
| `capture-throughput-<delay>-if<n>` | M2（部分） | 见第 3.2 节 |

### 2.2 FTPS：Pure-FTPd 1.0.54、ProFTPD 1.3.9c、vsftpd 3.0.5

- **结果文件**：[`spikes/storage-browser-ftp/results/wp12c-capture.json`](../../spikes/storage-browser-ftp/results/wp12c-capture.json)：`driver_capture.pass` 为 true，`test_exit` 为 0，`evidence_class` 为 “protocol-library proof; no application/native acceptance”；2026-11-01T05:19:19Z，macOS 27.0.1，Apple M2 Max，Docker 29.3.1，rustc 1.98.1，基础镜像 `alpine:3.24@sha256:be2656061b53…`。
- **绑定**：记录的 `source_sha256` 列出 65 个文件（spike、harness、`driver/ftp/*` 与 `captured_copy/*`）。本卡用 `git show <commit>:<path>` 逐一重算，65 个哈希全部等于合入提交 `9436aa55`（#947）中的文件；在当前 main `1204e6f7` 上其中 13 个已被后续 WP12 卡改动（例如 `retrieve.rs`、`captured_copy/runtime.rs`），所以本记录不覆盖这些改动。
- **方法**：`python3 -I harness/run.py up --with-nosize`、`capture`、`down`。no-SIZE 服务端是 opt-in 的捕获专用变体（同一 Pure-FTPd 1.0.54 源码去掉 `SIZE`），不说明未修改的 Pure-FTPd 缺少 `SIZE`。固件是 1 MiB 的零字节文件，所以耗时不代表吞吐。
- **结果**：17/17 通过；运行后各服务端已建立的连接数都为 0（`connections_released` 为 true）。

| 场景 | 服务端 | 验收 ID | 结果 |
| --- | --- | --- | --- |
| `capture-ok` | Pure-FTPd、Pure-FTPd raised、ProFTPD | B-R2 | 一次尝试、一次获取、一条数据连接；检查 `{NameBefore, BinaryType, SizeWhenOffered, PinnedDataChannel, AuthenticatedStreamEnd, NameAfter}`；`unique` 前后一致；SHA-256 等于固件；长度依据 Exact |
| `capture-ok-tls12` | 同上加 no-SIZE 变体 | B-R2 | TLS 1.2 同样通过；no-SIZE 变体的长度依据为 StreamEnd |
| `capture-no-size` | no-SIZE 变体 | B-R30 | FEAT 不含 `SIZE`，命令被禁用，`MLST` 仍给出 size/modify，长度依据 StreamEnd |
| `capture-change` | 四个 MLSD 服务端 | B-R3（只有 mtime） | 第一次写入后只改 `change.bin` 的 mtime：`sourceChangedDuringCapture` |
| `capture-cancel` | 四个 MLSD 服务端 | B-R13 | 首批字节后停止：先关数据连接，再 `ABOR`→226、`NOOP` 哨兵→226、200、`QUIT`→221；清理 3 次调用；permit 归还，没有残留连接；耗时 76–647 ms |
| `capture-not-qualified` | vsftpd | B-R2 的边界 | 没有 MLST/MLSD：在数据连接前以 `protocol` 拒绝，0 条数据连接 |

## 3. 性能

### 3.1 M1：现有远程 Open 的读取量与文件大小之比（B-R29）——已测

- **来源**：[#954](https://github.com/prisena/prisena/pull/954) 的描述（原始输出没有入库）；测量代码是被忽略的测试 `crates/prisena-parquet/src/lib.rs` `measure_remote_open_source_bytes`，输入由 `plugins/formats/parquet/native/src/lib.rs` `generate_captured_copy_measurement_fixtures` 生成。#954 的检查在 `fdb85fc6` 上运行，它与合入提交 `8d1823b1` 在 `crates/prisena-parquet` 与 `plugins/formats/parquet` 下没有差异。
- **口径**：用计数的 `ParquetRandomAccess` 包装本地文件，按 `ParquetOpenBudget::default()` 做远程 Open。这是远程 Open 的比值；副本 Open 走本地描述符路径，Page header 读得更少，M1 不测量它。应用的 Open 预算被冻结并截断到 Session 额度，可选索引的回退也可能改变读取次数。

| 文件 | 字节 | Open 读取字节 | 比值 | 512 MiB `parquetOpen` 预算 |
| --- | ---: | ---: | ---: | --- |
| demo | 346,300 | 263,836 | 0.7619 | 完成 |
| TPC-H SF0.1，默认页 | 20,912,586 | 20,920,922 | 1.0004 | 完成 |
| TPC-H SF1，默认页 | 238,371,071 | 238,430,138 | 1.0002 | 完成 |
| 8 MiB 页 | 33,555,099 | 4,195,187 | 0.1250 | 完成 |
| 513 MiB 负载，1 MiB 页 | 537,953,979 | 537,933,304 | 1.0000 | 被预算拒绝 |

结论：默认页大小下，远程 Open 几乎读完整个文件，与 ADR-0242 背景第 4 点的推断一致；512 MiB 的副本上限与远程 Open 的实际可达范围相当。

### 3.2 M2：SFTP 捕获吞吐（B-R28 的一部分）——部分已测

- **来源与绑定**：第 2.1 节 r2 的 `capture-throughput-*` 记录（`8acf14b2`，代码等于 `7b7c5bfc`）；第一轮（`08a3dcb3`）数值相近。
- **口径**：一份 96 MiB 文件，32 KiB `READ`，在途 8/16/32/64；netem 延迟加在服务端容器的出口（每个往返增加约该值），每个组合单次运行，回环；每条记录都读回并核对 qdisc。在途 64 用 4 MiB 窗口与 160 条队列，不是 D8 的传输配置。

| 服务端出口延迟 | 在途 8 | 在途 16 | 在途 32（D8） | 在途 64* |
| --- | ---: | ---: | ---: | ---: |
| 0 ms | 159.8 MiB/s | 179.5 MiB/s | 153.6 MiB/s | 180.9 MiB/s |
| 25 ms | 7.3 MiB/s | 13.7 MiB/s | 25.4 MiB/s | 47.7 MiB/s |
| 50 ms | 4.1 MiB/s | 7.9 MiB/s | 14.0 MiB/s | 14.9 MiB/s |

在途 32、50 ms 时实测 14.0 MiB/s，低于研究文档第 4.2 节按 `W·S/RTT` 估算的约 20 MiB/s；在途 64、50 ms 的两轮差异较大（第一轮 22.3 MiB/s），单次运行不足以判断。**未测**：64/256/512 MiB 的文件大小、200 ms 往返、Host CPU、代表最终设计的 RSS（这一轮 sink 在内存中）、与 OpenSSH `sftp` 或 lftp 的基线对比。

### 3.3 M3：FTPS 捕获吞吐、数据 TLS 恢复、大文件 `RETR` 的 ABOR 时序——大部分未测

- 数据连接恢复控制会话：作为功能检查已证明（第 2.2 节，`PinnedDataChannel`），未单独计时。
- 吞吐：**未测**。固件只有 1 MiB，每次捕获 17–580 ms，主要是建连与握手。
- 大 `RETR` 的 ABOR 时序：**未测**。`capture-cancel` 只覆盖 1 MiB 固件上首批字节后的停止。

### 3.4 M4：并发捕获期间 Host 的响应性（B-R27）——未测

只能由 owner 原生验收的第 11 步给出：两个 512 MiB 捕获同时进行时其他 Window 是否及时响应，以及两次捕获各自的耗时。设计上的依据是独立的 2 线程捕获运行时与有界写队列（`captured_copy/runtime.rs` 的测试 `captures_run_on_the_capture_runtimes_own_threads`），这不是性能证据。

### 3.5 M5：崩溃后的空间回收、Time Machine 与 Spotlight——未测

- 设计正确性已有：子进程崩溃模型证明写入中崩溃不留带名字的文件，创建与 unlink 之间崩溃只留零长度名字并由启动清理删除（`captured_copy/storage_tests.rs` 的 `a_crash_while_writing_leaves_no_name`、`a_crash_before_the_unlink_leaves_an_empty_name_that_startup_removes`）。
- **未测**：`kill -9` 前后的 `df`（owner 原生验收第 10 步）；`tmutil isexcluded "$TMPDIR"` 与 `mdfind` 是否看得到副本。SECURITY.md 与连接指南都把这两点写成未测项。

### 3.6 M6：捕获期间的变化矩阵（B-R3、B-R4、B-R5）——部分已测

- SFTP：追加、截断、改 mtime、rename-over 都被检测；同大小并恢复 mtime 的原地改写未被检测（按设计如实标注）。
- FTPS：只测了改 mtime，四个服务端都检测到；追加、截断、rename-over、同大小改写在 FTPS 上**未测**。
- B-R5（`LSTAT` 与 `OPEN` 之间名字被换）：只有设计正确性（`driver/sftp/capture_tests.rs` `a_name_swapped_between_lstat_and_open_is_a_change`），没有容器场景。

## 4. 设计正确性证据（摘要）

| 范围 | 代表性测试 |
| --- | --- |
| 内核、存储、配额、运行时 | `crates/prisena-core/src/captured_copy/{tests,storage_tests,runtime_tests}.rs`：例如 `a_copy_file_has_no_name_before_any_byte`、`the_quota_and_the_free_space_floor_refuse_before_any_byte`、`a_full_volume_while_writing_is_capture_disk_space`、`slots_bound_process_and_binding_concurrency`、`a_quota_or_volume_without_room_refuses_before_the_connection_attempt`、`a_bindings_attempt_budget_allows_four_captures_a_minute` |
| SFTP 传输 | `workspace_browser/driver/sftp/capture_tests.rs`：乱序与短读、`size` 前 EOF 与 `size` 处有数据、变化、symlink/目录/特殊文件、停止与清理、首次接触与 key 变化、rekey 预算（`captures_stay_below_the_rekey_threshold`、`a_server_rekey_mid_transfer_fails_as_protocol`） |
| FTPS 传输 | `workspace_browser/driver/ftp/retrieve_tests.rs`：`close_notify` 与 226/250、`MLST`/`SIZE`/`unique` 比较、数据证书替换与未恢复的会话、密文预算、首次接触不读 vault、ABOR/NOOP/QUIT 清理、浏览与捕获共享两个 permit |
| 来源交付 | `crates/prisena-format-worker-runtime/src/job/tests/captured_copy_tests.rs`；`crates/prisena-default-worker/src/catalog.rs` `a_directory_manifest_cannot_declare_captured_copies`；`src-tauri/src/format_plugin_runtime.rs` 中 ORC 不声明 `capturedCopy` 时返回 `unsupportedPath`（B-R25） |
| Parquet 副本 | `crates/prisena-default-worker/src/host_query_tests.rs` `captured_copy_recorded_operation_matrix_matches_local_oracle`、`captured_copy_deep_field_preview_matches_local_scope_and_rows`；`plugins/formats/parquet/native/src/document.rs` `captured_copy_source_facts_state_the_two_evidence_layers_without_local_identity` |
| Host 编排 | `workspace_browser/application/sftp_source/tests.rs`（端到端复制与 Copy Again、发布后 Connection 变化、取消与迟到完成、配额释放、尝试预算）；`ftps_source/tests.rs`；`src-tauri/src/host_open_copy_tests.rs`（事件顺序、`captured_copy` scope、单一终止事件）；`src-tauri/src/credential_vault.rs` 的解锁 sheet 取消测试 |
| 前端 | `tests/open-copy-{wire,frontend,native,session-ui,mock-scenario,connection-picker}.test.ts(x)` |

## 5. 未测或未做

- **原生验收**：全部未执行（B-R1、B-R2、B-R8、B-R14、B-R16、B-R19、B-R20、B-R23、B-R24、B-R26、B-R27 的原生部分）。
- **M2**：大小矩阵、200 ms、CPU、RSS 与基线；**M3**：吞吐与大文件 ABOR 时序；**M4**：全部；**M5**：`df`、Time Machine、Spotlight；**M6**：FTPS 的追加、截断、rename-over、同大小改写，以及 B-R5 的容器场景。
- **B-R23 的 `SameObservedObject`**：没有 UI 路径（Explorer 只发当前名字的选择，WebView 客户端也拒绝副本用其他选择），由 `workspace_browser/application/open.rs` 拒绝，但没有专门的测试。
- **WP12f 的 harness 重跑**（`c8df16a4`）没有入库结果文件；第 2 节的记录早于 WP12f 对传输代码的改动。
- D8 数值（512 MiB、2 GiB、2/1 个并发、2 GiB 可用空间下限、10 分钟 wall、32 KiB × 32 在途等）都是按 owner 授权委托采纳的提议值，可由测量修正；上面的测量都没有要求修改它们。
