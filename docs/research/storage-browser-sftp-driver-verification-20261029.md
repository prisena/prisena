# SFTP Namespace Driver 与协议 harness：WP10a 验证记录

日期：2026-10-29（评审修复、ADR、两轮复评修复与重跑：2026-10-30）。状态：**Driver 已实现、未接入应用**。`crates/prisena-core/src/workspace_browser/driver/sftp/` 是 crate 私有模块，没有任何应用路径调用它；Connection 变体、凭证 envelope、host key 信任记录与 UI 属于 WP10b，读取属于 WP12（D10）。依赖 pin 与认证/信任边界的决定是 [ADR-0237](../decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)；本文是它的验证记录，不是原生应用验收。

- **决定依据**：owner 的 D6 结论（2026-10-29，#912）：路线 B，russh 做 SSH 传输，SFTP v3 浏览子集由 Prisena 自己实现；v1 只接受 Ed25519/ECDSA 私钥（可带口令）与密码；首次信任显式确认，之后变化即停止。ADR-0237（Accepted）承接这一选择并记录 pin、边界、R1–R7 处理、预发布 `ssh-key` 风险与升级门禁。前序资料：[库选型原型](storage-browser-sftp-library-spike-20261029.md)、[SFTP/SSH 约束](storage-browser-sftp-ssh-20261029.md)、[完整设计](storage-browser-complete-design-20261029.md)第 3、5、6.2、6.4、7、10、11、14、16 节、[ADR-0235](../decisions/0235-freeze-storage-browser-observation-contract.md)。
- **证据类别**：【设计正确性】`cargo test` 中的单元测试（脚本化内存服务端与 transport、登记式测试 authority，无网络）；【协议库证明】`spikes/storage-browser-sftp/run.sh --driver` 用正式 Driver 驱动容器化 OpenSSH 10.3p1，以及用真实 russh 客户端与本机 TCP 对端、本机 russh 服务端做的输入与清理流量上限测试（第 7 节）；【性能测试】同一 harness 的单遍时间与进程峰值 RSS（本机回环，单次运行，不是 BrowserPolicy/D8 数值）。没有原生应用验收。
- **原始结果**：[`spikes/storage-browser-sftp/results/driver/`](../../spikes/storage-browser-sftp/results/driver/)（`python3 -I summarize_driver.py` 汇总，有失败检查时退出码为 1），来自 2026-10-30T00:21Z（UTC）的一次完整运行（第三轮复评修复之后，分支在 `origin/main` `012ef2c9` 之上）；被测 Driver 是 WP10a 分支提交 `cbbc343e`，运行时核心路径没有未提交改动（`environment.json` 的 `driverCommit`、`driverUncommittedPaths`）。22 个场景进程的 208 项语义检查全部通过，`run.sh --driver` 与 `summarize_driver.py` 退出码均为 0；同一提交上的失败路径自测（`--fail-check`）两者均退出 1（第 7.2 节）。russh 版本复测在 `results/russh-0.64.1/`、`results/russh-0.65.0/`。

## 1. 结论

1. **依赖**：`prisena-core` 采用 `russh = "=0.65.0"`，`default-features = false`，只开 `ring`。不开 `rsa`、`aws-lc-rs`、`flate2`。锁文件新增 68 个 crates.io 包，`ctutils` 0.4.2 → 0.4.7；没有补丁，不需要 `third_party` inventory。ADR-0237 记录这一 pin；唯一的预发布包 `ssh-key 0.7.0-rc.11` 由 russh 精确锁定，owner 选择 D6 时没有单独确认，作为已知风险与升级检查项。
2. **版本**：0.64.1 与 0.65.0 在原型 lane B 的全部场景中行为一致；0.65.0 含有 0.64.1 没有的修复（其中 #789 是会让整条会话永久停住的窗口记账错误），因此选 0.65.0（第 2 节）。
3. **Driver**：实现 WP0 冻结的 `NamespaceDriver`/`NamespaceOperation`，覆盖 handle 生命周期、按 request id 与本地 handle incarnation 归属、按请求顺序交付、EOF 只作 ServerReported、LSTAT probe（PathResolvable）、收齐回复 → CLOSE → 等 STATUS 的取消结算与超时退役 channel、浏览专用 channel（第 4 节）。评审后（第 7.1 节）：read-ahead 是请求序号窗口，越序回复不释放槽位且计入保留字节；SSH 输入从不超过授予额度；私钥解密任务有自己的 owner 且 KDF 工作量有上限；固定成本在派发时计费；每一步清理都受其票据的期限、调用与字节额度约束。复评后（第 7.2 节）：回复先测出解码后大小、容得下 retained bytes 才物化；票据期限过后不再发送任何清理报文；清理期间流上的读写合计（含 russh 自动回复）不超过票据字节，越界即本地结束，且不再发送任何报文。第三轮后（第 7.3 节）：每个在途请求按其回复到达后的实际持有量（owner + 最大 payload）预留；`finish` 开始时与票据之间连接暂停，没有生效的票据时不移动任何字节。
4. **协议库证明**：B06、B12、B21、B22 与认证、信任、敌意输入、越序回复窗口、被停止的私钥解密、清理额度与期限、10 万/100 万项单遍、清理归零都在容器上通过，并由场景自身的语义检查判定；探针失败、进程失败或测试失败都判为失败（第 6 节）。
5. **russh 的问题**：R1–R7 全部在 Driver 层规避或限定，残留风险与可报上游的问题清单见第 5 节（未提交 issue）。

## 2. russh 版本：0.64.1 与 0.65.0 复测

**方法**：用 `spikes/storage-browser-sftp/run.sh --lane-b`（只构建原型的自有编解码 lane，场景与 #916 相同：auth、behaviors、list、cancel、channels、evil、cleanup、hostkey-change）分别跑两个版本。0.64.1 在一份临时副本中运行，副本的 manifest 与锁只差 russh 版本（`cargo update -p russh --precise 0.64.1`，归档 SHA-256 `ba61e87b…8f58` 与 crates.io 索引一致）。为分辨宿主噪声，list 组又按 0.64.1、0.65.0 交替跑了两轮（`list-round2`、`list-round3`）。

**功能结果**（`python3 -I compare_versions.py results/russh-0.64.1 results/russh-0.65.0`）：两版本完全一致。首次接触被拒、固定后接受、换 key 后 `changedRefused`；三种加密私钥与密码成功，错误/缺失口令本地失败；仅 `ssh-rsa` 的端点 `NoCommonAlgo`；诱饵 agent 连接 0；10 万/100 万项集合哈希相同（`cbcd5925a9687e6a`、`21e485aba69e0a97`）；取消收齐 700 项后 CLOSE OK；EOF 优先退役可确认、CLOSE 优先不可确认（R1 两版本相同）；兄弟 channel 背压阻塞（R2 两版本相同）；四个敌意子系统结果相同，最大单次分配 64 KiB。

**时间**（单遍秒数，d100k/d1m，read-ahead 1/4/16）：

| 轮次 | 0.64.1 | 0.65.0 |
| --- | --- | --- |
| 第 1 轮（完整 lane B，0.65.0 先跑） | 0.79/0.41/0.42；7.16/3.37/3.28 | 4.04/1.32/1.14；23.08/3.46/3.36 |
| 第 2 轮（交替） | 0.93/0.42/0.46；7.82/3.41/3.31 | 0.95/0.43/0.42；7.94/3.36/3.30 |
| 第 3 轮（交替） | 0.87/0.44/0.41；22.39/9.29/7.67 | 3.44/1.25/0.89；35.31/8.60/6.81 |

第 1、3 轮的慢值同时出现在两个版本、主要落在串行（read-ahead 1）列举上，是宿主/Docker VM 负载噪声；安静的第 2 轮两版本相差不到 2%。时间不区分版本。

**源码差异**（0.64.1 → 0.65.0，crates.io 归档对比）：
- 修复 [#789](https://github.com/Eugeny/russh/issues/789)：窗口调整记账错误（`update` → `grow`），一个 channel 用完窗口可让整条会话的出站队列永久停住；
- `CHANNEL_OPEN(_CONFIRMATION)` 拒绝 `maximum_packet_size = 0`（否则写入永久阻塞）；
- `EXT_INFO` 每会话至多两次（`received_extensions` 有界）；
- 主机证书嵌套检查；keepalive 计时在认证前也重新武装（#791）；
- 新增的 agent session binding 与 signer 失败放弃路径本 Driver 不用。

两版本都受影响、仍开放的上游项：[#793](https://github.com/Eugeny/russh/pull/793)（密码瞬时缓冲清零）、[#802](https://github.com/Eugeny/russh/pull/802)（`3des-cbc` 最小包长检查，不在本 Driver 算法表内）、[#803](https://github.com/Eugeny/russh/pull/803)（P-521 签名的非规范 mpint 互通）。

**决定**：0.65.0。功能实测一致，而它包含 0.64.1 缺少的、与本 Driver 失败模式直接相关的修复。它发布于 2026-10-25（4 天），这一风险由 harness 复测覆盖；升级 pin 按 ADR-0237 的门禁执行（含完整通过的 `run.sh --driver` 与 OSV 查询）。

## 3. 特性与依赖记录

**特性**：只开 `ring`（复用 Host 已有的 `ring 0.17.14`）。不开 `rsa` 的依据（容器实测）：
- 服务端 RSA host key 只在端点**只**提供 RSA host key 时才是必需的。OpenSSH 默认同时提供 Ed25519/ECDSA host key，主 fixture 协商到 `ssh-ed25519`；
- 只提供 `rsa-sha2-512/256` 的端点（fixture 端口 2224）与只提供 `ssh-rsa` 的端点（端口 2223）都在协商阶段被拒绝（`UnsupportedPath`），没有观察到 host key，也没有发送凭证；
- 因此 `rsa 0.10.0-rc.18`（RUSTSEC-2023-0071）与 `pkcs1 0.8.0-rc.4` 不进入 Host 图。只提供 RSA host key 的端点在 v1 为 NotQualified，需要时由 owner 另行决定开 `rsa`。

**锁变化**：68 个新增包（下表）加 `ctutils 0.4.2 → 0.4.7`（后者修复根锁中 `ctutils` 落入的 RUSTSEC-2026-0385）。唯一的预发布版是 `ssh-key 0.7.0-rc.11`（russh 精确锁定）。带 build script 的新增包：`curve25519-dalek`（构建期后端检测）、`nix`；不新增 C 库。`pageant` 只在 Windows 目标编译。2026-10-30 rebase 到 `origin/main`（`012ef2c9`，其中 WP11a 给 `prisena-core` 加了 `rustls`/`tokio-rustls` 直接依赖）后，`crates/prisena-core/Cargo.toml` 与 `Cargo.lock` 都由 git 自动合并（无冲突、未手工改动），结果是两边依赖的并集；相对 main 的锁差异仍恰为这 68 个包加 `ctutils` 0.4.2 → 0.4.7，russh 一族（`russh 0.65.0`、`russh-cryptovec 0.62.0`、`russh-util 0.52.0`、`ssh-key 0.7.0-rc.11` 等）版本不变，`cargo metadata --locked` 与全部 `--locked` 检查通过。

| 许可证 | 包 |
| --- | --- |
| Apache-2.0 | pageant 0.2.5、russh 0.65.0、russh-cryptovec 0.62.0、russh-util 0.52.0 |
| Apache-2.0 OR MIT / MIT OR Apache-2.0 / MIT/Apache-2.0 | aead 0.6.1、aes-gcm 0.11.1、argon2 0.6.0、base16ct 1.0.0、base64ct 1.8.3、bcrypt-pbkdf 0.11.0、blake2 0.11.0、block-padding 0.4.2、blowfish 0.10.0、cbc 0.2.1、crypto-bigint 0.7.10、ctr 0.10.1、curve25519-dalek-derive 0.1.1、delegate 0.13.5、der 0.8.3、des 0.9.0、ecdsa 0.17.0、ed25519 3.0.0、elliptic-curve 0.14.3、enum_dispatch 0.3.13、ff 0.14.0、ghash 0.6.0、group 0.14.0、hex-literal 1.1.0、hkdf 0.13.0、keccak 0.2.2、kem 0.3.0、md5 0.8.1、ml-kem 0.3.3、module-lattice 0.2.3、p256 0.14.0、p384 0.14.0、p521 0.14.0、password-hash 0.6.1、pbkdf2 0.13.0、pem-rfc7468 1.0.0、phc 0.6.1、pkcs5 0.8.1、pkcs8 0.11.0、poly1305 0.9.1、polyval 0.7.3、primefield 0.14.0、primeorder 0.14.0、rfc6979 0.6.0、salsa20 0.11.0、scrypt 0.12.0、sec1 0.8.1、serdect 0.4.3、sha3 0.12.0、shake 0.1.0、signature 3.0.0、spki 0.8.1、sponge-cursor 0.1.0、ssh-cipher 0.3.0、ssh-encoding 0.3.0、ssh-key 0.7.0-rc.11、universal-hash 0.6.1、wnaf 0.14.1 |
| MIT | data-encoding 2.11.1、generic-array 1.4.5、nix 0.31.3 |
| MIT OR Apache-2.0 OR BSD-1-Clause | fiat-crypto 0.3.0 |
| BSD-3-Clause | curve25519-dalek 5.0.0、ed25519-dalek 3.0.0（声明已写入 [THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES.md)） |

**安全公告**：2026-10-29 用 OSV `querybatch` 逐包查询 68 个新增包、`ctutils 0.4.7` 与对照的 `russh 0.64.1`：0 条公告。同一接口对 `ctutils 0.4.2`、`rsa 0.10.0-rc.18`、`tokio 1.53.1`、`russh 0.60.2` 分别返回 RUSTSEC-2026-0385、RUSTSEC-2023-0071、RUSTSEC-2026-0386 与 18 条 russh 历史公告，说明查询有效。本机没有 `cargo audit`/`cargo deny`。根锁已有的 `tokio 1.53.1`（RUSTSEC-2026-0386，informational unsound）不在本 WP 范围内。

**决定记录**：[ADR-0237](../decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)（Accepted）记录 pin、认证与信任边界、R1–R7 的处理与残留、预发布 `ssh-key 0.7.0-rc.11` 的风险与升级门禁。

**门禁**：`bun run format-host:check` 通过（Host 与 schema 导出图在两个 macOS 目标上都不含引擎或额外 workspace 包；russh 不触发该门禁）。

## 4. Driver 设计与契约映射

**流程**（一个 `OperationSlice` = 一条 SSH 连接 = 一个浏览 channel）：
- `prepare`：拒绝不适用的请求形状（Binding、completion rule、能力 epoch、KeyRange 范围、非绝对或含 `.`/`..`/空分量/NUL 的 locator、超过 50 分钟的 wall、容不下一次建连加一个回复的 source bytes）；按 `reservation_deadline` 预留连接许可；记录 Slice 起点；从 `SftpBindingSource`（WP10b 的 vault/信任记录接缝）取 vault-static 材料并本地准入（受保护私钥的 bcrypt 轮数不超过 128）。没有网络 I/O。
- `begin`：只校验 Grant 与 Slice 的 Binding/epoch/deadline 与工作形状；`Continuation` 不可能出现（`SftpNoContinuation` 无值），`StartAfter` 拒绝（RestartOnly）。
- `next`：DNS（阻塞查询由带 exit guard 的任务持有）、TCP、SSH 握手（显式算法表；host key 与 pin 比对；首次接触/变化/证书都在认证前停止为 TrustChanged，并经 `report_host_key` 报告算法与 `SHA256:` 指纹）、私钥解密（独立任务，有自己的 exit guard）、认证、`sftp` subsystem、INIT/VERSION 作为一个 Authenticate 派发（最多读 64 KiB）；然后 OPENDIR/READDIR（Enumerate）或 LSTAT（ProbeName），每个物理请求一张 DispatchTicket，派发时记固定成本并先授予其回复的输入额度，只有 Observed 的回复才被发布。
- `finish`：每一步各用一张清理票据，期限取票据、Slice 清理期限与配置等待三者最小，调用与字节取票据额度与 Slice 剩余清理额度的较小者：收齐已派发回复（ConsumeFinalControlReply）→ CLOSE 并等待其 STATUS（CloseOwnedHandle）→ EOF 优先退役 channel、DISCONNECT（CloseOwnedChannel）→ 等待操作的任务退出（JoinOwnedTask，无 I/O）；每条报文只在其票据期限之前发送；连接从 `finish` 开始即暂停，每一步只在其票据准入后才放开，结束时再次暂停并取精确计数后才结算该票据，所以票据之间没有任何流量；每一步流上的读与写合计（含 russh 的自动回复）不超过该票据的字节；额度不足时不发该消息、本地结束连接；连接已被某个上限终止时不再为它申请清理票据、不再发送任何报文；未退出的工作带着连接许可留在 `Settlement.remaining`（Quarantined），只有最后一个工作真正退出时才释放许可。

| 设计要求 | 实现 | 证据 |
| --- | --- | --- |
| 有界输入（§11；B16） | `wire.rs`：包长在长度头处拒绝；名字数 ≤1024 且 ×12 ≤ 剩余字节；handle ≤256；状态文本/扩展/属性扩展有界；名字只借用切片，原始字节，无 UTF-8 转换 | 单元：`a_huge_declared_name_count…`、`a_declared_string_longer…`、`an_oversize_declared_reply…`；容器：evilbig/evilcount |
| SSH 输入与清理流量额度（§11；B16；评审 P0-3；复评 P1） | `TrackedStream` 读之前按剩余额度截断，额度处只 peek，多出的字节即终止连接（ProtocolInput）；额度：握手 64 KiB → 在途回复预留 + 64 KiB 控制流量（不超过 Slice source bytes）；清理阶段另有读写合计上限（`set_traffic_limit`）：每张票据的字节同时约束读取与写出，库的自动回复在内，写出超额同样终止连接；终止后不再发送任何报文；票据之间流暂停（`pause`：读写都等待、不终止，返回时没有进行中的 I/O，计数精确），新票据准入后才 `resume` | 单元（真实 russh 客户端 + 本机 TCP）：`a_handshake_flood_ends_at_the_handshake_allowance`、`reads_never_pass_the_input_allowance…`；单元（本机 russh 服务端）：`the_cleanup_traffic_bound_covers_automatic_replies`、`driver_finish_keeps_all_cleanup_traffic_within_its_allowance`、`nothing_moves_while_no_cleanup_ticket_is_live`；单元（本机 TCP）：`a_paused_stream_moves_nothing_until_resumed`；单元（内存）：`input_past_the_granted_allowance…`、`a_short_cleanup_allowance_retires_locally`、`no_cleanup_ticket_means_no_cleanup_traffic_at_all` |
| 按 request id 与 handle incarnation 归属（§10） | `engine.rs`：未知 id 毒化 channel；CLOSE 前退役 incarnation；本地拒绝旧 incarnation | 单元：`replies_are_attributed…`、`a_retired_incarnation_never_reaches_a_reused_handle`；容器：evilhandle |
| 有界 read-ahead 与顺序交付（§6.2、§6.4；评审 P0-1；复评 P0） | read-ahead 是请求序号窗口（已发未按序交付）；越序回复不释放槽位；越序回复、已解码条目（按实际容量）与已交付批次计入 retained bytes，每个在途请求预留其回复到达后的实际持有量（`Arrived` owner + 最大帧，预留、持有与解码峰值同一口径，超出预留的回复按 ProtocolInput 拒绝）；回复先不分配地测出解码后大小，与已持有字节、原始回复、其他在途预留合计容得下 retained bytes 才物化，否则在分配前以 Limit(Bytes) 结束；一批不跨两个回复 | 单元：`overtaking_replies_never_widen…`、`a_full_reply_arriving_out_of_order_holds_no_more_than_its_reservation`、`a_decoded_reply_must_fit_the_retained_bytes_before_allocation`、`an_eof_overtaking…`、`slice_entry_and_demand_bounds…`；容器：evilskew（窗口 2、越序 1）、list（窗口 = read-ahead） |
| EOF 不早于更早回复（B06） | EOF 只停止发新请求；按序交付到 EOF 且所有派发回复处理完才 End | 单元同上；容器：evilorder（EOF 越序 1 次，3 项，End） |
| EOF 只作 ServerReported（B21） | End 的 basis 为 ServerReported；EOF 之后仍有名字则 Unknown；不可表示名字计入 omissions | 单元：`a_normal_end_is_server_reported…`；容器：noexec、deep |
| LSTAT probe 语义（B22） | ProbeKind 为 PathResolvable；NO_SUCH_FILE → Indeterminate(UnknownCause)；PERMISSION_DENIED → Indeterminate(PermissionDenied)；ATTRS → PresentAt | 单元：`path_resolvable_probes_never_prove_absence`；容器：lookups |
| 成本（§10、§11；评审 P0-4） | 逻辑请求、物理尝试与 read-ahead 在发送时计入；回复（准时或迟到）只追加响应字节；未答请求以原固定成本完成；迟到回复字节只记在其派发上 | 单元：`assert_exact_costs`（stop、静默服务端、清理耗尽、越序、额度不足）；容器：每个结算结果都核对“逻辑请求 = 已发请求 + 认证”“read-ahead = 已发 read-ahead”与 authority 借记一致 |
| 取消结算（§10；B12；评审 P1-1；复评 P1） | stop 后不再派发；收齐 → CLOSE → STATUS；静默服务端按等待上限退役；每步受票据期限/调用/字节约束，期限过后不发任何报文（含强制 CLOSE 与 DISCONNECT）；票据之间连接暂停；无票据或额度不足时不发清理报文，本地结束连接；未退出工作计费 | 单元：`stop_collects…`、`a_silent_server_bounds_close…`、`exhausted_cleanup…`、`cleanup_waits_end_at_their_ticket_deadline`、`cleanup_never_sends_after_its_ticket_expires`、`a_short_cleanup_allowance_retires_locally`、`unexited_work_stays_paid…`；容器：cancel-slow/-exhausted/-stalled/-tight-bytes/-tight-deadline |
| 浏览与读取分 channel（§7） | 每个操作只有一个浏览 channel；WP12 读取用自己的 channel/连接 | 容器：channels |
| 认证限制（D6；评审 P0-2） | 只接受 Ed25519/ECDSA OpenSSH 私钥（bcrypt ≤128 轮）或密码；RSA/DSA/sk/证书与其他格式、超额 KDF 在 `prepare` 拒绝；错误口令本地 Unauthorized；解密任务持有秘密副本与自己的 exit guard | 单元：`rsa_and_foreign_formats…`、`an_unbounded_key_derivation…`、`an_abandoned_key_decode_stays_paid…`、`work_left_by_an_interrupted_connect…`；容器：auth（含被停止的 128 轮解密） |
| host key 判定（D6） | `trust::decide`：无 pin → FirstContact；不同 → Changed；证书 → CertificateRefused；均在认证前停止 | 单元：`first_contact_refuses…`、`host_keys_are_decided…`；容器：auth、hostkey-change |
| 背压期限（§6.2） | 上次需求的 `backpressure_deadline` 已过时以 Limit(Backpressure) 结束，不为滚动长期占住 handle | 单元：`a_consumer_past_its_backpressure_window…` |
| 结算不提前归零（§10） | live 只来自真实 owner；任务退出由其 exit guard 被丢弃判定，没有计时器归零；许可停靠在全部未退出工作上，最后一个退出才释放 | 单元：`unexited_work_stays_paid…`、`an_owner_parked_on_several_works…`、`work_left_by_an_interrupted_connect…` |

**SourceTraits**：ConnectionHandle、NoGlobalOrder、RestartOnly、ForwardOnly、TraversalObservation、EofAndAllPriorReplies、Name(PathResolvable)、身份 None、查找 Unknown、提示 None、containment Unknown、metadata（size、mtime，无 etag/身份）；qualification 为 client Supported、server Unknown（只测了 OpenSSH 10.3p1）、configuration Unknown、application NotQualified。completion rule：`QualifiedSource { clamp_to_generation: false, profile: "SFTPv3\0\x01" }`。

**限额**：`ProtocolLimits::PROTOTYPE`（包 256 KiB、名字/回复 1024、handle 256、路径 4096、在途 64、read-ahead 4）、`TransportLimits::PROTOTYPE`（channel 队列 100 条、窗口 2 MiB、包 32 KiB、连接 10 s、settle 5 s、retire 2 s、disconnect 500 ms、join 250 ms）、握手输入 64 KiB、控制输入 64 KiB、每请求输入预留（最大回复 × 9/8）、清理消息估算 512 字节、KDF 128 轮，都是原型值。`ProtocolLimits::within` 把 D8 的 `ProtocolInputLimits` 只收窄不放宽；`SftpDriverConfig::validate` 要求 read-ahead × 最大回复 ≤ russh channel 队列（R2/R3）。

## 5. russh 0.65.0 的问题与上游清单（未提交 issue）

| # | 问题（0.65.0 源码位置） | 上游状态 | Driver 层处理 | 残留 |
| --- | --- | --- | --- | --- |
| R1 | 客户端先发 CLOSE 时，`session.rs:287-295` 先删协议层 channel 记录，服务端的 CLOSE 在 `client/encrypted.rs:529-531` 被当作未建立而忽略；`Channel::wait()` 收不到 Close，会话级 sender 条目留到连接结束 | 未见对应 issue（#110、#674 处理的是其他关闭路径） | 一律 EOF 优先，只在服务端沉默且票据仍有调用额度时强制 CLOSE；每个操作的连接随操作结束，泄漏条目随之释放 | 强制关闭到连接结束之间，一个条目最多存活到 `finish` 结束 |
| R2 | 会话循环以 `chan.send().await` 转发 CHANNEL_DATA（`client/encrypted.rs:611`），一个不消费的 channel 停住整条连接 | [#730](https://github.com/Eugeny/russh/pull/730) 提出 backlog + 按消费补窗口，未合并 | 一个连接只有一个浏览 channel；read-ahead × 最大回复 ≤ channel 队列容量；操作结束即丢弃 channel（也解除阻塞） | 服务端把回复拆成很小的 CHANNEL_DATA 时队列更早填满，影响只限本操作的连接 |
| R3 | 不强制接收窗口；窗口随数据到达而非消费重新打开（`session.rs:316-320`、`encrypted.rs:598-611`） | [#770](https://github.com/Eugeny/russh/issues/770)（客户端忽略 `adjust_window`）开放；#730 未合并 | socket 读取受输入额度约束（握手 64 KiB；在途回复预留 + 64 KiB；清理票据字节），超出即以 ProtocolInput 结束连接；重组缓冲上限（一帧 + 300 KiB）；未知 id 毒化 | 每次协议事件重新授予额度，敌意服务端在两次事件之间最多多送“在途预留 + 64 KiB”，总量受 Slice source bytes 约束；回复被拆成极小 SSH 包时可能用尽额度（ProtocolInput） |
| R4 | rekey 时只验签，不回调、不比较首次 host key（`client/mod.rs:2042-2078`） | 未见对应 issue | `kex_done` 第二次调用即返回错误结束会话（Protocol）；Slice 字节上限截到 768 MiB、wall 截到 50 分钟，使连接在 russh 自身 1 GiB/1 h 客户端 rekey 之前结束 | 服务端配置了更激进的 RekeyLimit 时操作以 Protocol 失败（显式重试） |
| R5 | RSA 用户私钥签名依赖 `rsa 0.10.0-rc.18`（RUSTSEC-2023-0071） | 等 `rsa` 上游 | 不开 `rsa`；RSA 用户私钥在 `prepare` 按公钥头拒绝，什么都不发给服务端；RSA host key 端点 NotQualified | 无 |
| R6 | 默认算法表含 `ssh-rsa`（SHA-1），默认特性带入 aws-lc/flate2 | 设计如此 | 显式 Preferred；关闭默认特性 | 无 |
| R7 | `decode_secret_key` 把整段 base64 拼进普通 `String`（`keys/format/mod.rs:51`）不清零 | 密码缓冲清零见 [#793](https://github.com/Eugeny/russh/pull/793)（开放）；私钥路径未见 issue | 不用 `decode_secret_key`：直接用 ssh-key 的流式 PEM 解码与 `Zeroizing` 解密缓冲；只在认证调用前、于独立阻塞任务中解码，任务持有秘密副本与 exit guard，调用方放弃等待时仍计费到它结束 | ssh-key PEM 解码器内部的小块缓冲与 russh 认证报文缓冲仍可能留有瞬时副本 |

**可报上游的问题清单**（草稿，未提交）：
1. *Client-initiated `CHANNEL_CLOSE` makes the peer's `CHANNEL_CLOSE` invisible and leaks the session channel entry* — 复现：本仓库 spike 的 `cleanup` 场景（CLOSE 优先 3 s 内无确认、EOF 优先 1 ms 内确认）；建议：对已发出 CLOSE 的 channel 保留记录直到对端 CLOSE，再转发 `ChannelMsg::Close` 并删除。
2. *Host key is not re-checked on key re-exchange* — 建议：rekey 完成时以新 host key blob 调用 `check_server_key`，或在 blob 与首次不同时直接失败。
3. *Per-channel backpressure blocks the whole session (`chan.send().await` in the read loop)* — 引用 #730 与 #770；复现：spike `channels` 场景（不消费的 R channel 让兄弟 channel 的 REALPATH 阻塞 3 s）。
4. *Receive window is reopened on arrival rather than consumption* — 与 3 同源；建议按消费补窗口并对超窗数据报协议错误。另：会话读取总量没有上限，`SSH_MSG_IGNORE` 在非 strict-kex 的握手中可无限送达（复现：`a_handshake_flood_ends_at_the_handshake_allowance` 的对端；评审在不设读取上限时实测握手读到 1,050,128 字节才因连接预算超时）。
5. *`decode_secret_key` keeps a non-zeroized copy of the key body* — 建议：用 `Zeroizing<String>` 收集，或直接委托 ssh-key 的流式 PEM 解码。

## 6. 协议库证明（容器化 OpenSSH 10.3p1）

**环境**：Apple Silicon，macOS 27.0.1，Rust 1.98.1 release 测试二进制；Docker Desktop 29.3.1，Alpine 3.24（digest 固定）OpenSSH 10.3p1、`iproute2-tc 7.0.0-r0`；端口 2222/2223/2224 只绑定 `127.0.0.1`；`/data` 为 tmpfs；全部秘密在 `mktemp -d` 中运行时生成，退出时连同容器与镜像删除。每个场景一个进程，`/usr/bin/time -l` 取峰值 RSS；同一二进制不做 SFTP 工作的 baseline 为 8.1 MiB。每个场景先输出结果与语义检查，再断言检查；`driver_result.py` 在缺结果、检查失败或进程失败时退出 1，`run.sh --driver` 记录全部结果后在任何场景失败时退出 1；`summarize_driver.py` 对每个结果再查进程退出码、测试结果、`passed` 与每项检查，任何一项不成立即退出 1。服务端探针命令失败或缺必需字段时记为 `probeOk: false`、不编造数字，任何“服务端空闲”检查随之失败。每个结算结果都核对：票据各完成一次且有效、owner 只因实际退出而释放、逻辑请求 = 已发请求 + 认证、read-ahead = 已发 read-ahead、authority 借记一致。命令：

```sh
cd spikes/storage-browser-sftp
./run.sh --driver            # 本轮 85 s（镜像层已缓存，含 release 测试二进制增量构建）；任一检查失败则退出 1
python3 -I summarize_driver.py
./run.sh --driver --only cleanup --fail-check --results DIR   # 失败路径自测：必须退出 1
```

**认证与信任**（`auth.json`、`hostkey-change.json`）：首次接触以 TrustChanged 停止，报告 `ssh-ed25519` 与和 `ssh-keygen -lf` 一致的指纹；确认后：Ed25519 + 口令、ECDSA P-256 + 口令、密码均列出 `/data/small`（8 项）；错误口令、缺失口令在握手之后、发出任何认证请求之前于本地解密失败（Unauthorized），错误密码被服务端拒绝（Unauthorized）；ssh-keygen 生成的 RSA-3072 私钥在 `prepare` 以 UnsupportedPath 拒绝，连接次数 0；仅 `ssh-rsa` 与仅 `rsa-sha2-*` 的端点都在协商时拒绝且没有观察到 host key；`HOME` 指向诱饵 `~/.ssh`、`SSH_AUTH_SOCK` 指向计数 socket 时 agent 连接 0。换 host key 后以 Changed/TrustChanged 停止，观察到的是新 key，认证次数 0。

**被停止的私钥解密**（P0-2，`auth.json` 的 `stoppedKeyDecryption`）：`ssh-keygen -a 128` 生成的 Ed25519 私钥（约 0.9 s 解密），开始 300 ms 后 stop：终态 Stopped，结算 253 ms，资源 Quarantined，结算时 live 为任务 1、秘密副本 475 字节、许可 1；345 ms 后解密任务实际结束，remainder 归零。修复前这段工作在连接关闭后既不计费也不占许可。

**B21**（`behaviors.json`）：`/data/noexec`（`r--`）readdir(3) 50 项，SFTP 0 项 + EOF → End，basis ServerReported，`completed_basis` 为 ServerReported；4000 字节路径的目录 readdir(3) 6 项，SFTP 5 项 → ServerReported。没有 Qualified。

**B22**（`behaviors.json`）：叶名不存在（ENOENT）、父项是文件（ENOTDIR）、父项是符号链接环（ELOOP）都得到 NO_SUCH_FILE，Driver 均给出 Indeterminate(UnknownCause)；父目录不可搜索得到 Indeterminate(PermissionDenied)；存在的文件为 PresentAt。在其余条件全部成立时 `proves_name_absence` 仍为 false。四个非 UTF-8 原始名字按原字节 LSTAT 均为 PresentAt。

**B06、越序与敌意子系统**（`evil-*.json`，read-ahead 2）：

| fixture | 结果 | 峰值 RSS |
| --- | --- | --- |
| evilbig（NAME 声明 512 MiB 并流出 256 MiB） | 长度头处拒绝，Failed(Protocol/ProtocolInput)；channel 毒化后不再读取，随连接结束；网络读入 69,226 字节；资源 Released | 11.5 MiB |
| evilcount（声明 0xFFFFFFF0 个名字） | Failed(Protocol/ProtocolInput)；CLOSE OK，EOF 退役得到服务端 CLOSE | 11.5 MiB |
| evilhandle（handle 字节 `ff fe 80 00`） | 2 项，End ServerReported | 11.6 MiB |
| evilorder（EOF 先于更早的 NAME） | 3 项，EOF 越序 1 次，End ServerReported，没有提前完成 | 11.5 MiB |
| evilskew（扣住第一个 READDIR，其后的都立即回答，空闲 1 s 才放出第一个；P0-1） | 200 项，End ServerReported；窗口最大 2、越序最多 1、共 22 个 READDIR；保留与预留峰值 524,520 字节（= 2 × 按新口径的预留） | 11.8 MiB |

**单遍列举**（`list-*.json`；时间从 `prepare` 起含连接与认证；集合哈希与原型完全相同）：

| 目录 | read-ahead | 单遍 | 首批 | 峰值 RSS | 窗口最大 | 结束后服务端进程/fd、客户端任务 |
| --- | --- | --- | --- | --- | --- | --- |
| 10 万 | 1 / 4 / 8 | 0.77 / 0.37 / 0.35 s | 25.0–25.6 ms | 26.3–27.2 MiB | 1 / 4 / 8 | 0/0、0 |
| 100 万 | 1 / 4 / 8 | 7.41 / 3.31 / 3.32 s | 25.6–26.7 ms | 26.5–26.7 MiB | 1 / 4 / 8 | 0/0、0 |

100 万项 10,004–10,011 个 SFTP 请求（约 1 万次 READDIR，含一个清理 CLOSE），结算的逻辑请求等于其中的派发请求加一次认证；网络读入 154.5 MB；重组缓冲峰值 15,413–34,710 字节；峰值 RSS 不随目录规模增长。read-ahead 4 与 8 在本机回环上没有可分辨的差别，与原型的观察一致（大目录耗时主要在服务端逐项 lstat 与 `ls -l` 格式化）。比原型（9.3 MiB）高的部分来自测试二进制、运行时与每项 `NativeEntry` 的分配器高水位，不是保留的目录内容。

**B12 与清理额度**（`cancel-*.json`，`/data/d1m`，read-ahead 8；harness 的票据额度为 8 次调用、4 MiB、4 个任务，Slice 清理额度为 16 次、16 MiB、4 个任务、10 s）：

| 场景 | 结果 |
| --- | --- |
| slow（netem 回复方向 +25 ms） | 5,098 项后 stop，7 个 READDIR 在途；收齐 7 个迟到回复 → CLOSE OK → EOF 退役得到服务端 CLOSE → DISCONNECT，92 ms；Released，live 0；逻辑请求 60（= 59 个 SFTP 请求 + 认证）、read-ahead 57（修复前分别记为 60/50）；服务端 sftp-server 0、data fd 0 |
| exhausted（authority 拒绝全部清理票据） | `ConsumeFinalControlReply`、`CloseOwnedChannel`、`JoinOwnedTask` 被拒：不发 CLOSE、EOF、DISCONNECT，清理调用 0；7 个未回复派发以原固定成本完成（abandoned）；逻辑请求 60（修复前 53）；不等待任务即结算，Quarantined（socket 1、任务 1、许可 1），12 ms 后会话任务实际退出、remainder 归零；服务端随会话结束释放 handle |
| stalled（首批 98 项后 SIGSTOP sftp-server） | 7 个已在途的回复收齐（107,891 字节）后发出的 CLOSE 无应答；5 s 后放弃 CLOSE，EOF 退役 2 s 无应答后强制 CLOSE，DISCONNECT：结算 7,005 ms，Released；服务端被停住的 sftp-server 仍持有目录 fd，SIGCONT 后退出归零 |
| tight-bytes（每张票据 4 KiB） | 收齐迟到回复需要约 105 KB：读满 4,096 字节后连接以输入超额结束，0 个迟到回复、7 个 abandoned；之后不发 CLOSE、EOF、强制 CLOSE 或 DISCONNECT，也不再申请退役票据，清理调用 0（复评后自查修正：此前记有 1 次清理调用与一次实际写不出去的 DISCONNECT）；清理读取恰为 4,096 字节；Released；服务端归零 |
| tight-deadline（每张票据 200 ms，SIGSTOP sftp-server） | 与 stalled 相同的静默服务端，结算 404 ms（stalled 为 7,005 ms）：CLOSE 等待与 EOF 退役都在各自票据期限结束；期限已过，不发强制 CLOSE 与 DISCONNECT（复评 P1；复评前同一场景的记录是两者都在期限后发出）；Released；SIGCONT 后服务端归零 |

客户端只能为自己拥有的资源计费：被停住的服务端进程在 SIGCONT 之前一直存在，这一点由服务端探针如实记录。

**清理归零**（`cleanup.json`）：列举 10 万项前客户端 fd 6、tokio 任务 0、服务端 sftp-server 0；首批之后 fd 7、任务 1、服务端 1 个 sftp-server 持有 1 个目录 fd、2 个 sshd-session；结束后客户端 fd 6、任务 0，服务端全部为 0。

**分 channel**（`channels.json`）：同一连接上开两个 SFTP channel，停住其中一个的 sftp-server：它的 LSTAT 2 s 无应答；另一个 channel 同时完整列出 10 万项；被停 channel 以 EOF + 强制 CLOSE 退役后，另一个 channel 的 LSTAT 正常；SIGCONT 后被停的 sftp-server 退出，断开后服务端归零。

**SSH 层洪泛不能经 OpenSSH 复现**：sshd 对 subsystem 会话丢弃其 stderr（`ignore_fderr`），OpenSSH 也不会发送大量 `SSH_MSG_IGNORE`。中间一次运行用一个向 stderr 写 64 MiB 的敌意子系统验证过：客户端收到的 stderr 为 0 字节、网络读入 3,798 字节，30 s 后子系统退出时会话结束。因此 P0-3 由第 7 节的单元测试证明（真实 russh 客户端对本机 TCP 洪泛对端），该 fixture 未保留。

## 7. 评审与两轮复评修复（2026-10-30）

### 7.1 第一轮评审

独立评审（Codex）结论“修完 P0、P1 后可以合并”，并在副本中复现了下列问题。逐条处理：

| # | 问题 | 修复 | 证据 |
| --- | --- | --- | --- |
| P0-1 | 越序回复绕过 read-ahead 与内存上限（补发只看在途数；read-ahead 2、retained 8,200 字节时积累 65 个回复） | read-ahead 改为请求序号窗口（已发未按序交付），越序回复不释放槽位；越序回复、已解码条目（`shrink_to_fit` 后按实际容量）、已交付批次与每个在途请求的满回复预留统一计入 retained bytes；切批检查切后总量 | 单元 `overtaking_replies_never_widen_the_read_ahead_window`（同样配置：只发 2 个 READDIR，窗口 2、越序 1、峰值 ≤ 8,200 字节）；容器 evilskew |
| P0-2 | 私钥解密任务在认证超时/stop 后继续运行却不计费；KDF 轮数不限（`u32::MAX` 可通过） | 准入：bcrypt 轮数 1–128、salt 1–64 字节、cipher 可解密，否则 UnsupportedPath（解码路径同样检查）；依据：本机 release 每轮约 7 ms（16 轮 109 ms、100 轮 704 ms、128 轮 889 ms），ssh-keygen 默认 16、常见加固 100。解密在 `spawn_key_decode` 的阻塞任务中进行，任务持有秘密副本与 exit guard（live 为任务 1 + 副本字节），guard 随输出一起被消费或丢弃；被放弃的解密进入 `ConnectFailure.pending`；许可经 `park_until_all_exit` 停靠到全部未退出工作上，最后一个退出才释放 | 单元 `an_unbounded_key_derivation_is_refused_before_any_work`、`an_abandoned_key_decode_stays_paid_until_it_ends`、`work_left_by_an_interrupted_connect_stays_paid_until_every_exit`、`an_owner_parked_on_several_works_waits_for_the_last_exit`；容器 auth 的被停止解密 |
| P0-3 | SSH 输入字节只统计不强制（IGNORE 洪泛使握手读到 1,050,128 字节才超时） | `ConnectRequest.input_limit`、`SftpConnection::set_input_limit`：`TrackedStream` 读之前按剩余额度截断，额度处只 peek，多出即 kill（ProtocolInput，`fault()` 报告）；额度在派发前授予（回复预留 = 最大回复 × 9/8），回复处理后重算，`can_issue` 保证合法回复不会被截断；清理阶段按各票据字节授予 | 单元（真实 russh）`a_handshake_flood_ends_at_the_handshake_allowance`（无限 IGNORE：≤64 KiB 即以 ProtocolInput 结束，远早于连接预算）、`reads_never_pass_the_input_allowance_and_excess_ends_the_stream`；单元（内存）`input_past_the_granted_allowance_ends_the_connection`（64 MiB stderr 洪泛） |
| P0-4 | 取消漏计已派发请求与 read-ahead（派发 6 次结算 3 次；exhausted 应计 60 实计 53；slow read-ahead 57 结算 50） | 固定成本（逻辑请求、物理尝试、read-ahead）在发送时计入；回复只追加响应字节；迟到与放弃路径保留原固定成本；迟到字节只记在其派发上，清理票据只记额外的 SSH 层字节 | 单元 `assert_exact_costs`（按服务端请求日志精确断言，替换原 `>=`）；容器：每个结算结果核对，exhausted 60、slow 60/57 |
| P1-1 | 清理不遵守 CleanupTicket（静默 CLOSE 在 10 ms 票据下实际等 ~198 ms；calls/bytes 未执行） | `CleanupLedger`：每张票据的期限 = min(票据、Slice 清理期限、配置等待)，调用与字节 = min(票据、Slice 剩余)；CLOSE、EOF、DISCONNECT、强制 CLOSE 依次各需 1 次调用与 512 字节估算，读取受剩余字节约束；任务等待改为 `JoinOwnedTask` 票据（无 I/O）；额度不足即不发、本地结束；`close()` 不再隐藏等待 | 单元 `cleanup_waits_end_at_their_ticket_deadline`（默认 5 s/2 s 等待下 < 500 ms）、`a_short_cleanup_allowance_retires_locally`（无调用 / 1 KiB）；容器 tight-bytes、tight-deadline、exhausted |
| P1-2 | 容器 harness 不能可靠判定失败 | 场景先输出结果与语义检查再断言；`driver_result.py` 在缺结果、检查失败或进程失败时退出 1；`run.sh --driver` 汇总失败并以 1 退出；`summarize_driver.py` 同样以 1 退出 | 解析器探针：缺结果（退出码 101）→ 1、检查失败 → 1、通过 → 0；当时一轮 22 个进程 207 项检查全部通过 |
| P1-3 | 依赖 pin 缺 ADR | [ADR-0237](../decisions/0237-adopt-russh-for-the-read-only-sftp-driver.md)（Accepted），`DESIGN_DECISION.md` 登记（下一个 provisional 为 0238），BUILD.md 与 manifest 注释指向它 | — |

### 7.2 复评

独立复评（Codex）结论“修完剩余 P0、P1 后可以合并”：P0-2、P0-3、P0-4、P1-3 关闭，P0-1、P1-1、P1-2 部分关闭，并用复现补丁实证了下列缺口。逐条处理（复评的反例都改写为本仓库的回归测试）：

| # | 问题 | 修复 | 证据 |
| --- | --- | --- | --- |
| P0 | 解码膨胀在分配之后才检查 retained 上限（包上限 4,096、retained 8,200 字节时，一个尺寸合法、含 100 个短名字的回复在返回 Limit(Bytes) 之前已计入 13,836 字节） | `deliver_listing` 先不分配地遍历名字，测出解码后大小（一个 `ReadyReply` + 每项一个 `NativeEntry` + 名字字节）；它与已持有字节、原始回复容量、其他在途回复的预留合计超过 retained bytes 时，在分配前以 Limit(Bytes) 结束；否则按精确容量物化 | 单元 `a_decoded_reply_must_fit_the_retained_bytes_before_allocation`（同一配置：峰值 ≤ 8,200 字节，0 个条目被物化） |
| P1 | 清理票据到期后仍发送强制 CLOSE 与 DISCONNECT（`timeout_at` 会先轮询立即就绪的发送；10 ms 票据下 `forcedCloseSent`、`disconnectSent` 都为 true） | 每条报文发送前显式检查期限：CLOSE、EOF、强制 CLOSE、DISCONNECT 都只在 `Instant::now() < deadline` 时发送，`close()` 也丢弃已过期的 DISCONNECT；期限后只在本地结束 | 单元 `cleanup_never_sends_after_its_ticket_expires`；容器 tight-deadline（复评前的记录是两者都在期限后发出，现在都不发，见第 6 节） |
| P1 | 清理字节额度没有覆盖 russh 自动产生的流量（真实 russh 服务端每毫秒 keepalive，票据与 Slice 都限 16,384 字节时，清理读入 14,796、写出 10,276，合计 25,072 字节） | `TrackedStream` 增加读写合计上限（`SftpConnection::set_traffic_limit`）：清理的每一步从上一步结束处起至多移动其票据字节，读与写合计，库的自动回复在内；读取按剩余额度截断，写出超过剩余额度即终止连接；被拒绝或没有票据时额度冻结在当前值，下一个字节就终止连接 | 单元（本机 russh 服务端，每毫秒 keepalive）`the_cleanup_traffic_bound_covers_automatic_replies`（16 KiB 上限内结束，不等满 2 s）、`driver_finish_keeps_all_cleanup_traffic_within_its_allowance`（复评的完整生产路径 prepare → begin → next → finish：合计 ≤ 16,384）；单元（内存）`no_cleanup_ticket_means_no_cleanup_traffic_at_all` |
| P1 | harness 仍会把失败证据判为成功：探针 `{"error":…}` 被读成三个 0、`server_idle` 为 true；摘要不看 `process.exit`、`testResult` | 探针命令非零退出或输出无法解析时返回错误；`server_counts` 只有在没有错误、`sshdSessionProcesses` 与每个 sftp-server 的 pid/dataFds/dataDirFds 都是数字时才给出 `probeOk: true`，否则数字留空；“服务端空闲”要求 `probeOk`；`summarize_driver.py` 对每个结果检查进程退出码、`testResult`、`passed` 与每项检查；`run.sh --fail-check` 给每个场景加一项必失败检查 | 单元 `a_failed_server_probe_never_reads_as_idle`；`cceeb76a` 上的自测 `./run.sh --driver --only cleanup --fail-check`：baseline 与 cleanup 都判为 FAILED（进程 101、结果检查 1），`run.sh` 与 `summarize_driver.py` 都退出 1，cleanup 自身 9 项检查仍通过 |

另外两项：复评补丁中“单个阻塞线程被占用、私钥解密仍在排队时连接预算结束”的反例（P0-2 已关闭）保留为回归测试 `a_queued_key_decryption_cut_off_by_its_connect_budget_stays_paid`；修复后自查发现，输入或清理流量上限终止连接之后，`finish` 仍会为它申请退役票据并请求 DISCONNECT（写不到线上，但记了 1 次清理调用、`disconnectSent` 为 true）。现在已终止的连接不再收齐回复、不申请 CLOSE 或退役票据、不再请求任何报文，只在本地结束（`cceeb76a`）；`a_short_cleanup_allowance_retires_locally`、`input_past_the_granted_allowance_ends_the_connection` 与容器 tight-bytes 的新检查覆盖这一点（tight-bytes 的清理调用由 1 变为 0）。

### 7.3 第三轮复评

第三轮复评（Codex）确认上一轮四项的原反例都已通过（期限后发送、探针/摘要假通过关闭；未发现 D6 回退），结论“修完剩余 3 项 P1 后可以合并”。逐条处理：

| # | 问题 | 修复 | 证据 |
| --- | --- | --- | --- |
| P1 | 在途预留只有 `max_packet + 4`，回复到达后却按 `Arrived` 本身加 payload 容量计费（read-ahead 2、retained 8,200：扣住首个回复、让第二个满尺寸回复先到，峰值 8,303 字节） | `reply_reservation()` = 回复到达后的实际持有量（`Arrived` owner + 最大帧）；`can_issue`、在途预留、`prepare` 的“至少容得下一个回复”与解码峰值都用这一口径（解码中的回复也按到达时的持有量计）；到达的回复若持有超过其预留，按 ProtocolInput 拒绝（引擎已在长度头处拒绝超长帧，属防御） | 单元 `a_full_reply_arriving_out_of_order_holds_no_more_than_its_reservation`（同一服务端：8,200 字节下只有 1 个 READDIR 在途；恰为两份预留时窗口 2、越序 1，峰值不越界）；`overtaking_replies_never_widen_the_read_ahead_window` 改为以两份预留为界 |
| P1 | 换清理票据期间旧额度仍放行流量，下一张票据被拒时间隙流量不入账（准入时注入 150 ms 停顿后拒绝：1,056 字节未计入） | `TrackedStream` 增加暂停：`pause()` 置位后读写都返回 Pending（等待、不终止），并等进行中的读写结束后返回精确计数；`finish` 开始即暂停，每一步结束时先暂停取最终计数再结算票据，新票据准入后 `bound_cleanup` 设好界限才 `resume`；被拒或额度不足时保持暂停；`close()` 先暂停再杀 socket；无票据时若仍有字节移动（按设计为 0）则明确计入清理成本，不丢弃 | 单元（本机 russh 服务端）`nothing_moves_while_no_cleanup_ticket_is_live`（`CloseOwnedChannel` 准入耗时 150 ms，拒绝与准入两种情形：期间 0 字节，结算的清理字节等于票据计费之和）；单元 `a_paused_stream_moves_nothing_until_resumed`；每个内存测试在关闭时断言暂停期间没有流量 |
| P1 | 新增真实 SSH 测试在默认并行下不稳定（connect、`next` 阶段各失败一次） | 根因已确认：russh 客户端在 `WaitingAuthServiceRequest` 阶段收到 SERVICE_ACCEPT/EXT_INFO 以外的报文即报 `Inconsistent`（russh 0.65.0 `client/encrypted.rs`），而测试服务端的 1 ms keepalive 从连接建立起就会发 GLOBAL_REQUEST。测试服务端不再配置 keepalive，改为在 SFTP CLOSE 请求或客户端 EOF 之后才开始不断向客户端开 session channel（russh 客户端自动回 CHANNEL_OPEN_FAILURE），流量与调度时序无关；key 解密反例的连接预算由 200 ms 放宽到 1 s（解密在预算结束前无法开始，放宽不改变它证明的事） | 默认并行连跑：SFTP 模块 12 次、整个 `prisena-core` 5 次，全部通过 |

修复前的红灯核对（临时撤掉修复，跑完即恢复）：撤掉暂停时 `nothing_moves_while_no_cleanup_ticket_is_live` 在拒绝情形下测得等待期间移动 264,192 字节，`a_paused_stream_moves_nothing_until_resumed` 读取未等待；预留改回 `max_packet + 4` 时满尺寸越序回复超过预留，`a_full_reply_arriving_out_of_order_holds_no_more_than_its_reservation` 失败。

## 8. 设计正确性（单元测试，`cargo test -p prisena-core workspace_browser::driver::sftp`）

63 个测试，另有 9 个 `#[ignore]` 的容器场景；默认并行下 SFTP 模块连跑 12 次、整个 `prisena-core` 连跑 5 次全部通过（第 7.3 节）：
- `wire`：非 UTF-8 名字原样且不碰撞、缺失属性为未知；超大名字数在迭代前拒绝；声明长度超过实际字节为截断而非分配；未知属性标志与尾随字节；扩展属性有界；状态文本有界；VERSION 必须为 3 且扩展有界；REALPATH 恰好一个有界名字；请求长度编码；D8 策略只收窄。
- `engine`：任意到达顺序按 id 归属；未知 id 毒化；超大长度头不预留；旧 incarnation 不发送到复用的 handle；CLOSE 等待该 handle 的全部回复；被丢弃的等待不丢数据；服务端 EOF 结束 channel 与退役计数；subsystem 拒绝。
- `transport`：读取不越过输入额度、超额即终止流；真实 russh 客户端面对 IGNORE 洪泛在 64 KiB 内以 ProtocolInput 结束；被放弃的私钥解密持续计费到结束、guard 随输出移交；排队中被连接预算截断的私钥解密带着秘密副本与许可计费到实际运行结束；面对从客户端 EOF（或 SFTP CLOSE）起不断向客户端开 channel、由 russh 自动拒绝的本机 russh 服务端，清理的读写合计（含自动回复）停在 16 KiB 上限；同一服务端上完整的 prepare → finish 生产路径清理合计不超过票据与 Slice 的 16,384 字节，结算与票据计费一致；`CloseOwnedChannel` 准入耗时 150 ms（拒绝或准入两种情形）期间流上 0 字节移动，全部清理字节都记在票据上；暂停的流读写都等待、不终止，恢复后照常移动。测试服务端不再从连接一开始就发 keepalive（会与认证竞争：russh 客户端在 SERVICE_ACCEPT 之前收到 GLOBAL_REQUEST 即报 Inconsistent），其流量只在 SFTP channel 使用之后开始。
- `harness`（无容器）：探针出错、缺字段或字段非数字时 `probeOk` 为 false，从不被当作服务端空闲。
- `credential`、`trust`、`account`：Ed25519/ECDSA 有无口令均准入；RSA 与其他格式在连接前拒绝；KDF 轮数 0、129、`u32::MAX` 在准入与解码路径都不运行 KDF 即拒绝；错误/缺失口令本地 Unauthorized；端点/用户/秘密文本有界；首次接触/匹配/变化/证书判定；停靠的 owner 只在工作真正退出时释放；停靠在多个工作上的 owner 只在最后一个退出时释放；批次付款在 Drop 时释放。
- `tests`（完整 prepare → begin → next → finish）：EOF 越序不完成（B06）；越序回复不扩大窗口、不越过保留字节；满尺寸越序回复不超过其预留（8,200 字节下只有 1 个在途，恰为两份预留时窗口 2 且峰值不越界）；解码后会越过保留字节的回复在物化前拒绝（0 个条目被分配）；正常结束 ServerReported、不可表示名字降为 KnownTruncated（B21）；stop 后收齐 → CLOSE → STATUS（B12）；静默服务端的 CLOSE 与退役有界；票据期限截断全部清理等待，期限过后不发强制 CLOSE 与 DISCONNECT；无调用或字节不足的票据本地退役，字节上限终止连接后不再发送任何报文、不再申请退役票据；没有清理票据时不再读写任何字节；清理票据耗尽时不发清理报文且成本保留；输入洪泛以 ProtocolInput 结束且不越过授予，之后 `finish` 不移动任何字节；被中断的连接留下的会话任务与解密任务带着许可计费到最后一个退出；未退出工作持续计费直到真正退出（B12）；被拒绝的完成不发布任何条目；host key 在认证前判定并报告；RSA 在 `prepare` 拒绝且 0 连接；PathResolvable probe 不证明缺失（B22）；背压期限；Slice 条目上限与需求切批；畸形/超大回复为协议输入错误；begin 拒绝 StartAfter 与外来请求且同步释放许可、超长 wall 拒绝；SourceTraits；read-ahead 必须容得下 russh channel 队列；stop 唤醒前后注册的等待者。多个测试以 `assert_exact_costs` 按服务端请求日志核对成本；每个内存测试在关闭连接时断言暂停期间没有任何流量。

## 9. 未完成、限制与需要决定的点

- **接入**：Driver 未接入应用（WP10b/WP7）；`SftpBindingSource` 需由 WP10b 实现在 vault 与信任记录之上。
- **只测了 OpenSSH 10.3p1**：ProFTPD mod_sftp、AWS Transfer、Windows OpenSSH 等需逐端点资格化；server qualification 仍为 Unknown。SSH 层洪泛只能用单元测试的本机对端证明（第 6 节末）。
- **不支持**：keyboard-interactive（只用 `password` 方法）、证书与 CA、RSA host key/用户私钥、PPK/PKCS#8 等非 OpenSSH 格式私钥、bcrypt 超过 128 轮的私钥、home 相对路径（locator 必须是绝对路径）、跨 Slice 续列。
- **预发布依赖**：`ssh-key 0.7.0-rc.11`（ADR-0237 的已知风险与升级检查项）。
- **containment**：未做 LSTAT/REALPATH 预检，SourceTraits 声明 Unknown；客户端选择目录不构成服务端隔离（完整设计第 3 节）。
- **同名目录替换不可检测**：SFTP v3 没有 inode，批次的 `DirectoryObservation` 只能是 Unchanged。
- **测量条件**：本机回环、单次运行；没有高 RTT/WAN 测量；时间与 RSS 不是 D8 数值；输入与清理的各项额度也是原型值。
- **清理字节是读写合计**：清理期间服务端持续发 keepalive 等报文时，russh 的自动回复也计入票据字节，额度会更早用尽；此时连接在本地结束、不发 DISCONNECT（不影响已交付的结果，服务端随 TCP 断开释放会话）。
- **清理期间连接暂停**：`finish` 开始时与两张票据之间，客户端不读不写；服务端此时发来的报文留在内核缓冲区，下一张票据生效后才读取并计入该票据，被拒绝时随本地结束丢弃。
- **测试 authority**：`TestAuthority` 代替 WP2 的真实 authority（含票据额度的发放方式），接入时要用真实登记表复核。
- **契约相关的私有适配**（详见交付说明）：时钟接缝、`settle_operation` 的调用方、completion profile 的编号空间、清理票据的 calls/bytes/tasks 语义、建连预算。

## 补记：CR-1 之后（2026-10-30）

[ADR-0238](../decisions/0238-revise-storage-browser-contract-v2.md) 第 11 条把迟到回复的字节记回它们各自的派发，清理票据只计清理交换本身，上文“契约相关的私有适配”也都已改用契约 v2 的接缝。tight-bytes 场景随之改为每张票据 64 字节：7 个迟到回复（108,164 字节）记在原派发上；任何经 SSH 分帧的 CLOSE 都放不进 64 字节，所以不发 CLOSE、EOF 或 DISCONNECT，清理调用与清理字节都为 0，连接在本地退役。在 CR-1 合并分支上用 `run.sh --driver` 重跑：全部场景通过（tight-bytes 按新口径）。上文第 160 行附近的 tight-bytes 结果是旧口径下的记录。
