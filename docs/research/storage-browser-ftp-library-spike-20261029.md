# FTP/FTPS 只读浏览：Rust 库选型原型（WP11a-0）

日期：2026-10-29。**状态：原型结论，待 owner 选定（D7）。** 本文不是 ADR、依赖采用、已实现能力或 native 验收；没有修改根 `Cargo.toml`、`Cargo.lock` 或任何 workspace crate，也不授予应用任何 FTP 网络、凭证、浏览或读取权限。原型是不进入 workspace 的 [`spikes/storage-browser-ftp/`](../../spikes/storage-browser-ftp/README.md)，记录的运行结果是 [`results/20261029-macos-arm64.json`](../../spikes/storage-browser-ftp/results/20261029-macos-arm64.json)。

- **依据**：[执行计划](storage-browser-execution-plan-20261029.md)第 2 节 D7 与“2026-10-29 结论”、第 5–6 节、第 8 节、WP11a/WP11b 卡片；[完整设计](storage-browser-complete-design-20261029.md)第 3、5、6.2、6.4、7、10、11、13、14、16 节（B06、B14、B21）；[FTP/FTPS 调研](storage-browser-ftp-ftps-20261029.md)。
- **D7 已定规则**：凭证只经已验证的 TLS 发送；不提供任何降级（`AUTH TLS` 失败即失败）；数据通道必须 `PROT P`；LIST 降级默认 NotQualified。本原型只回答“用哪条实现路线满足这些规则”，并给出明文 FTP 的建议。
- **证据类别**（每条结论标注其一，四类不能互相替代）：
  - 〔协议〕协议文本的宣称（RFC）；
  - 〔实现〕读客户端源码得到的实现事实；
  - 〔服务端〕容器中真实服务端实际协商或返回的行为；
  - 〔实测〕本原型对客户端的测量或测试（容器矩阵、性能、伪服务端单元测试）。

## 1. 结论

**推荐：在已有的 tokio + tokio-rustls + rustls（ring）之上手写一个最小只读 FTPS 客户端，不采用 suppaftp 作为依赖。** suppaftp 可作为参考实现。

理由（详见第 3–5 节）：

1. **依赖足迹为零新增 crate。** 手写路线只用 Host 图中已有的身份与 feature（tokio 1.53.1；tokio-rustls 0.26.4 的 `ring`/`tls12`；rustls 0.23.43 的 `ring`/`std`/`tls12`；rustls-pki-types 1.15.1；ring 0.17.14）。在仓库副本中把它们加到 `prisena-core` 之后，`Cargo.lock` 只多出 4 条依赖边，没有新的包〔实测〕。suppaftp 路线新增 `suppaftp`、`lazy-regex`、`lazy-regex-proc_macros` 三个包，并给 Host 的 rustls/tokio-rustls 打开 `logging` feature〔实测〕。
2. **suppaftp 有几处行为与 D7 和完整设计的完成证据要求冲突，不打补丁无法满足**：
   - `TransferStream::finish()` 收到 226/250 后只返回 `()`，完成回复的文字被丢弃〔实现〕。因此 Pure-FTPd 的 `226 Output truncated to 2000 matches` 不可见：同一个被截断的列举，手写路线判为 KnownTruncated，suppaftp 路线只能判为 ServerReported〔实测，真实 Pure-FTPd 与伪服务端各一次〕。这直接违反 B21。
   - `abort()` 只读一条 226 或“426+226”就返回〔实现〕。三种服务端的真实回复顺序都不符合这个假设〔服务端〕：
     - ProFTPD 先回 `226 Abort successful` 再回 `426`，suppaftp 的下一条命令收到旧的 426，控制连接错位一条，5 次中 5 次〔实测〕；
     - Pure-FTPd 先回传输的 `226 1000002 matches total`，再回 ABOR 的 226，同样错位，5/5〔实测〕；
     - vsftpd 回 `426` 再回 `225`，suppaftp 报错，但流其实是同步的，5/5〔实测〕。
   - 默认 PASV 连接服务端宣告的地址；必须由调用方打开 `set_passive_nat_workaround(true)` 才使用控制连接对端〔实现、实测〕。
   - 数据连接的 TLS 握手在收到 150 之后才开始〔实现〕。若服务端先做 TLS 再发 150，就会死锁〔实测，伪服务端〕。三种容器服务端都没有这样做〔服务端〕。
   - 自带的 `mlsd()`/`list()` 把整个目录收进 `Vec<String>`，按有损 UTF-8 解码，单行不限长〔实现〕。1M 项目录的峰值堆为 178–234 MB〔实测〕。
   - 隐式 FTPS 需要 `deprecated` feature，而且不发送 `PBSZ`/`PROT`，原型只好自己补发〔实现、实测〕。
   - `PASS` 命令以 trace 级别原样写进日志〔实现〕；当前 Host 没有安装 logger，这是潜在风险。
   - 路径参数只接受 `&str`，无法表达非 UTF-8 路径〔实现〕。
   - 4 个月内从 9.0.0 发到 12.2.1，主版本变化频繁〔crates.io 元数据〕。

   若仍选 suppaftp，需要把它作为 inventoried snapshot 放进 `third_party/`，用补丁修上述各点（见第 5.2 节）。修补面接近手写客户端本身，却多了一份上游同步负担。
3. **手写路线在三种服务端的矩阵上全部达到 D7 与 B06/B14/B21 的要求**〔实测〕：
   - TLS 1.3 与 1.2 的数据连接都实际复用了会话；
   - 只收到 TCP FIN 时判为未经认证的结束；
   - 截断提示可见；
   - 所有服务端顺序下 ABOR 都能结算；
   - 100k 与 1M 项目录的单遍峰值堆约 275 KB，与目录规模无关。

   生产代码约 1,470 行（非注释行）：控制/数据状态机约 730 行，其余是有界回复读取、MLSD 解析、TLS 配置、完成证据与限额。MLSD 解析和完成证据的代码，两条路线都需要。作为对照，suppaftp 的 tokio 路线连同共享模块约 2,700 行，而且采用它之后仍要写这部分解析与证据代码〔实测，按同一口径计数〕。
4. **明文 FTP 建议 v1 不支持**（NotQualified），理由见第 6 节。

## 2. 候选与淘汰

| 候选 | 版本与维护（检索日 2026-10-29） | TLS 栈 / 依赖 | 结论 |
| --- | --- | --- | --- |
| 手写最小客户端 | — | tokio + tokio-rustls + rustls（ring），全部已在 Host 图中 | **推荐** |
| [suppaftp](https://github.com/veeso/suppaftp) | 12.2.1（2026-10-15，提交 `18e0a88b`），MIT OR Apache-2.0，MSRV 1.88；仓库活跃，4 个未关闭 issue | `tokio-rustls-ring`：tokio-rustls/rustls（ring），另加 chrono、lazy-regex、regex、thiserror、async-trait、pin-project、log | 深入评估（读源码＋运行），不建议直接采用 |
| [async_ftp](https://github.com/dani-garcia/rust_async_ftp) | 6.0.0（2021-11-04）；仓库最后推送 2023-08-19 | `secure` 拉入 rustls 0.20.9、tokio-rustls 0.23.4、ring 0.16.20、webpki 0.22.4〔实测 `cargo tree`〕 | 淘汰：旧 TLS 栈与 Host 重复，事实上已停止维护 |
| [ftp（rust-ftp）](https://github.com/mattnenterprise/rust-ftp) | 3.0.1（2018-04-15） | 同步；openssl 0.9 | 淘汰：停止维护，使用 OpenSSL |
| remotefs-ftp | 1.0.0（2026-09-15） | 包装 suppaftp ^12 | 淘汰：继承 suppaftp 的问题，还多一层只返回完整列表的抽象 |
| OpenDAL FTP（`opendal-service-ftp` 0.59.5） | 2026-10-18 | 包装 suppaftp ^10.0.2（`tokio-rustls-ring`） | 淘汰：同上，列举不流式，也隐藏数据通道细节 |
| curl（libcurl 绑定）0.4.51 | 活跃 | C 依赖 libcurl，另需 TLS 后端 | 纸面淘汰〔协议/文档〕：libcurl 有合适的 FTP 策略开关（`CURLUSESSL_ALL`、`FTP_SKIP_PASV_IP`），但它引入 C 依赖和第二套 TLS 栈，不符合“只用 rustls、无 C 依赖”；完成回复文字只能从调试回调取得 |
| libunftp | 0.24.0 | — | 不适用：这是服务端库 |

## 3. 评估项结果

“手写”与“suppaftp”两列使用同一份 rustls 配置（显式 ring provider，信任根或叶证书固定，每个 Session 一个复用缓存）和同一个有界 MLSD 解析器。差异只来自传输与状态机。

### 3.1 TLS

| 子项 | 手写 | suppaftp | 类别 |
| --- | --- | --- | --- |
| 显式 FTPS | 三种服务端通过，协商结果为 TLS 1.3（vsftpd 控制连接带 HelloRetryRequest），也可强制 TLS 1.2 | 通过（`into_secure` 自动发 `PBSZ 0`/`PROT P`） | 实测 |
| 隐式 FTPS | vsftpd、ProFTPD 通过；Pure-FTPd 没有隐式监听 | 需 `deprecated` feature，且要手工补 `PBSZ`/`PROT` | 实测；Pure-FTPd 一项为〔服务端〕 |
| 只用 rustls | 是，ring provider 由 `builder_with_provider` 显式传入 | 是（`tokio-rustls-ring`），由调用方提供 `ClientConfig` | 实现 |
| 自定义信任 | 两种都通过：自签 CA 根；叶证书 SHA-256 固定（握手签名仍用 provider 算法验证） | 调用方 `ClientConfig` 决定，同样可行 | 实测 |
| 主机名校验 | 证书名不符时握手失败；无关 CA 报 `UnknownIssuer`；固定值错误报 `ApplicationVerificationFailure`；三种情况都没有发出 `USER`/`PASS` | 无关 CA 同样失败 | 实测 |
| `AUTH TLS` 失败 | 类型状态保证 `Session` 只在 TLS 建立后存在，不存在明文登录 API。真实拒绝（vsftpd 关闭 TLS 的监听返回 530）和伪服务端拒绝都直接失败；伪服务端记录到的命令只有 `AUTH TLS` | `into_secure` 返回错误，不会自动回退；但 `login()` 在明文流上同样可调用，策略要靠调用方保证 | 实测；suppaftp 的 API 一项为〔实现〕 |
| 234 之后的明文注入 | 发现缓冲区里有多余字节就拒绝 | 丢弃 BufReader，注入字节无声消失（安全，但不报告） | 实测（伪服务端） |

### 3.2 数据通道

| 子项 | 结果 | 类别 |
| --- | --- | --- |
| PROT P | 三种服务端都返回 200；Pure-FTPd `-Y 3`、vsftpd `force_local_data_ssl`、ProFTPD `TLSRequired on` 均要求数据通道加密 | 服务端 |
| TLS 会话复用 | 同一个 `Arc<ClientConfig>` 与 ServerName 用于控制和数据连接，数据连接的 `handshake_kind` 为 `Resumed`。手写路线在 TLS 1.3 与 1.2、显式与隐式下都如此；suppaftp 路线在 TLS 1.3 的显式与隐式下如此（TLS 1.2 未用它测） | 实测 |
| 复用的反证 | 客户端关闭复用后：vsftpd（`require_ssl_reuse=YES`）返回 `522 SSL connection failed: session reuse required`；ProFTPD（默认要求复用）返回 `425 Unable to build data connection: Operation not permitted`；Pure-FTPd 不要求复用，完整握手也接受 | 服务端 |
| close_notify | 三种服务端都在数据关闭时发送 close_notify。ProFTPD 随后立即关闭 TCP；vsftpd 与 Pure-FTPd 先等待客户端的 close_notify | 服务端 |
| 只收到 TCP FIN | 中继在 [::1] 上丢掉最后一个告警大小的记录（TLS 1.3 为 19 字节；TLS 1.2 为类型 21，长度 26/18），再给客户端发 FIN。覆盖范围：三种服务端的显式 FTPS（TLS 1.3 与 1.2），以及 vsftpd、ProFTPD 的隐式 FTPS（TLS 1.3）。所有情形下控制连接都照常回 226，客户端都得到 `TlsUnauthenticatedEof`，判为 `Unknown`，不作为完成证据。suppaftp 路线只测了 TLS 1.3，结果相同 | 实测 |
| close_notify 在库中的暴露 | rustls 0.23.43 只有在收到 close_notify 后才返回 `Ok(0)`，否则返回 `UnexpectedEof`；tokio-rustls 0.26.4 原样传递 | 实现 |
| suppaftp 对 FIN 的处理 | `TransferStream` 把 `UnexpectedEof` 透传给调用方的读取器，因此可以识别。但 `finish()` 依旧返回成功；自带的 `mlsd()` 把它映射成无类型的 `BadResponse` | 实现、实测 |

### 3.3 被动模式

| 子项 | 结果 | 类别 |
| --- | --- | --- |
| EPSV 优先 | 三种服务端都支持 EPSV。手写路线默认 EPSV，只在 500/501/502/504 时改用 PASV；IPv6 控制连接上不发 PASV | 实测 |
| PASV 忽略服务端 IP | 三种服务端都配置成宣告 127.0.0.2（路由到 lo0，无监听）。手写路线记录宣告地址，并连接控制对端 127.0.0.1，成功。suppaftp 默认去拨 127.0.0.2，3 秒内建不起数据连接；打开 `set_passive_nat_workaround(true)` 后成功 | 实测 |
| 由调用方控制 | 手写：`PassivePolicy`（EPSV→PASV、仅 EPSV，测试用的仅 PASV）。suppaftp：`set_mode`、`set_passive_nat_workaround`、`passive_stream_builder` | 实现 |

### 3.4 MLSD

| 子项 | 结果 | 类别 |
| --- | --- | --- |
| 有界解析 | 64 KiB 固定缓冲。行上限 8 KiB：超长行不复制，计为跳过。facts 上限 32、名字上限 4096 字节、`unique` 上限 128 字节，都在分配前检查。名字保留原始字节，非 UTF-8 不替换。裸 LF、无分隔符、空名、`/` 或 NUL、`.`/`..`、末行无 CRLF 都分别计数 | 实测（单元与伪服务端） |
| 完成判定 | 只有“数据端收到 close_notify 后 EOF，且控制回复为 226/250”才是完成；文字中带已知截断提示则为 KnownTruncated。其他正向回复（例如 225）或又一个 1xx 判为 Unknown；4xx/5xx 判为 Failed；没有回复、只有 FIN 或明文数据通道的 EOF 判为 Unknown | 实测 |
| Pure-FTPd 截断 | 默认 `-L 2000:5`：`MLSD /n100k` 收到 1998 个条目和 cdir/pdir，回复 `226 Output truncated to 2000 matches`。手写路线判为 `KnownTruncated{2000}`；suppaftp 路线看不到这段文字，判为 ServerReported | 服务端；实测 |
| Pure-FTPd 计数 | 成功回复 `226 N matches total` 统计的是实际发出的行（含 cdir/pdir），不能证明覆盖：`/small` 静默跳过了含制表符和 LF 的两个名字，回复仍是 `16 matches total` | 服务端 |
| ProFTPD 跳过 | `HideFiles` 命中的文件与悬空符号链接被静默跳过，回复 `226 Transfer complete`。只能作为 ServerReported，不能升级为 Qualified | 服务端 |
| 名字中的 LF | ProFTPD 以 ASCII 方式发送 MLSD（150 文本为 “ASCII mode”）。名字 `new\nline.txt` 被拆成一个幻影条目 `new` 和一行无法解析的 `line.txt`，客户端只能把后者计为 1 次跳过。由此推断换行被转成了 CRLF。名字中的换行可以伪造列举行 | 服务端（拆分方式为推断） |
| vsftpd | 不支持 MLSD/MLST：`FEAT` 中没有，MLSD 返回 500。按 D7 默认（不提供 LIST 降级），vsftpd 不可浏览。另外它 `LIST` 一百万项目录时返回 `500 OOPS: malloc`，会话随即结束；在 TLS 控制连接上，这条 OOPS 以明文写出，客户端看到的是 TLS 层的无效数据，于是退役连接 | 服务端；实测 |
| Alpine 的 Pure-FTPd 包 | 以 `--with-minimal` 构建，MLSD 返回 `500 Unknown command`。原型改用同一上游 1.0.54 源码的默认构建 | 服务端（构建配置） |

### 3.5 取消与清理

手写路线的流程：

1. 先丢弃数据连接（不发 close_notify），让服务端阻塞的写失败；
2. 发 `ABOR`；
3. 读回复，直到出现 2xx 或 5xx；
4. 发 `NOOP`，读到 200 才认为控制状态已知；
5. 任何一步超时或出错，就退役连接。

三种服务端各重复 5 次：

| 服务端 | 取消位置 | ABOR 之后的回复 | NOOP 哨兵 | 结算耗时 | suppaftp `abort()` |
| --- | --- | --- | --- | --- | --- |
| ProFTPD | `/n1m` 读到 5000 项后 | `226 Abort successful` | 先收到迟到的 `426 Transfer aborted. Data connection closed`，再收到 200；同步，5/5 | ≈9 ms | 返回成功，迟到的 426 留给下一条命令（`NOOP` 收到 426，`QUIT` 收到 NOOP 的 200），5/5 错位 |
| Pure-FTPd（上限已放宽） | `/n1m` 读到 5000 项后 | 先收到 `226 1000002 matches total`：服务端没有因数据连接关闭而停止，把整个目录走完才回复 | `226 Since you see this ABOR must've succeeded`，然后 200；同步，5/5 | ≈3.0–3.1 s | 返回成功，留下 ABOR 的 226，5/5 错位 |
| vsftpd | `LIST /n100k` 收到 512 KiB 后（字节预算） | `426 Failure writing network stream.`，`225 No transfer to ABOR.` | 200；同步，5/5 | ≈15–19 ms | 报错 `unexpected response 225`，但流其实同步，5/5 |

- RFC 959 描述两种情形：传输仍在进行时先回 426、再回 ABOR 的 226；传输已完成时只回 226〔协议〕。实际观察到的顺序〔服务端〕：
  - ProFTPD 与第一种情形相反，先回 ABOR 的 226，再回 426；
  - Pure-FTPd 把客户端已中止的传输当作完成，先回传输的 226，再回 ABOR 的 226；
  - vsftpd 用 225 而不是 226 确认 ABOR。

  三者都不符合 suppaftp 假设的“426+226 或单个 226”。只有哨兵能在不依赖顺序的情况下确认同步〔实测〕。
- Pure-FTPd 在数据连接关闭后仍走完整个目录，并对一个被客户端中止的传输回复成功〔服务端〕。因此取消的结算时间受服务端整遍耗时约束，这是 B12 隔离与清理额度必须考虑的。手写路线在取消路径上一律给出 `Partial(Cancelled)`，不采信这条 226〔实测〕。
- B06“数据 EOF 之后又来 426/451”：真实服务端没有自然出现。伪服务端在数据端发送 close_notify 后回 451 或 426，两条路线都判为 Failed〔实测〕。
- ABOR 始终无回复：手写路线在 300 ms 结算额度到期后判为 `ControlState::Unknown` 并退役〔实测，伪服务端〕。
- 协议状态不明：vsftpd 的明文 OOPS 和缺少完成回复，都导致退役而不是复用〔实测〕。
- 连接清理：每次矩阵运行与性能运行之后，客户端进程内的 socket 数恢复到运行前的值，各容器内 ESTABLISHED 连接数为 0〔实测〕。

### 3.6 服务端矩阵

| | vsftpd 3.0.5-r3（Alpine） | Pure-FTPd 1.0.54（上游源码，默认特性） | ProFTPD 1.3.9c-r0 + mod_tls |
| --- | --- | --- | --- |
| 显式 FTPS | 通过（LIST） | 通过（MLSD） | 通过（MLSD） |
| 隐式 FTPS | 通过（LIST） | 服务端不支持 | 通过（MLSD） |
| 要求会话复用 | 是（522） | 否 | 是（425） |
| MLSD | 无 | 有；默认上限 2000，超过后回复截断提示 | 有；静默跳过隐藏项与 facts 失败项 |
| 截断（FIN）注入 | 判为 Unknown | 判为 Unknown | 判为 Unknown |
| ABOR 顺序 | 426 → 225 | 传输 226 → ABOR 226 | ABOR 226 → 426 |
| 1M 项目录 | `LIST` 失败（OOPS: malloc） | 约 2.2 s | 约 29 s |

### 3.7 性能

方法：

- 每遍是一个独立进程，在 `/usr/bin/time -l` 下运行；
- 登录之后、列举之前重置计数分配器，记录本遍的峰值堆增量；进程最大 RSS 来自 `time -l`；
- 客户端是 release 构建，与服务端经 Docker Desktop 的 127.0.0.1 端口转发通信；
- 两条路线的流式读取使用同一个解析器，每 1024 项交付一批，交付后立即丢弃；
- `supp-collect` 是 suppaftp 自带的 `mlsd()`，返回 `Vec<String>`。

〔实测，中位数，ms / 字节〕：

| 服务端 · 目录 | 路线 | 单遍时间 | 峰值堆增量 | 最大 RSS | 数据字节 |
| --- | --- | --- | --- | --- | --- |
| Pure-FTPd · 100k | 手写流式 | 242 | 274 KB | 8.6 MB | 15.4 MB |
| | suppaftp 流式 | 251 | 343 KB | 9.5 MB | 15.4 MB |
| | suppaftp `mlsd()` | 246 | 18.5 MB | 29.7 MB | — |
| Pure-FTPd · 1M | 手写流式 | 2,178 | 275 KB | 8.6 MB | 154.9 MB |
| | suppaftp 流式 | 2,157 | 344 KB | 9.5 MB | 154.9 MB |
| | suppaftp `mlsd()` | 2,217 | 178.2 MB | 196.1 MB | — |
| ProFTPD · 100k | 手写流式 | 2,894 | 275 KB | 8.6 MB | 21.0 MB |
| | suppaftp 流式 | 2,922 | 344 KB | 9.6 MB | 21.0 MB |
| | suppaftp `mlsd()` | 2,937 | 24.1 MB | 35.7 MB | — |
| ProFTPD · 1M | 手写流式 | 29,036 | 276 KB | 8.6 MB | 210.9 MB |
| | suppaftp 流式 | 29,165 | 345 KB | 9.6 MB | 210.9 MB |
| | suppaftp `mlsd()` | 28,765 | 234.2 MB | 260.5 MB | — |
| vsftpd · 100k（LIST，仅计行） | 手写 | 389 | 175 KB | 8.4 MB | 11.5 MB |
| vsftpd · 1M（LIST） | 手写 | 服务端约 1.9 s 后失败 | — | — | — |

100k 每格 3 遍、1M 每格 2 遍，取中位数；同一格内各遍相差都在 15% 以内（多数在 3% 以内）。

- 单遍时间由服务端决定：同一客户端对 Pure-FTPd 约 71 MB/s，对 ProFTPD 约 7.3 MB/s〔实测〕。首批 1024 项送达时间：Pure-FTPd 约 5–6 ms，ProFTPD 约 60 ms〔实测〕。
- 流式路线的峰值堆与目录规模无关；`mlsd()` 随目录线性增长〔实测〕。
- ProFTPD 的 1M 项目录一遍约 29 s，超过 HDFS 发现额度的 15 s 量级；若 BrowserPolicy 给 FTP 的 Slice 设类似的期限，这类目录只能进入 `Partial`/`CoverageLimited`（设计第 6.2 节）。这是 D8 的输入，不是本文给出的数值。
- 每遍结束后，客户端 socket 数从 0 回到 0，服务端 ESTABLISHED 为 0〔实测〕。

### 3.8 依赖足迹

| 项 | 手写 | suppaftp |
| --- | --- | --- |
| TLS 栈 | rustls 0.23.43（ring），与 Host 相同 | 同左；另开 rustls/tokio-rustls 的 `logging` |
| C 依赖 | 无新增（ring 已在 Host 中） | 无新增 |
| 新增包（相对 Host 图） | 0〔实测：在仓库副本中修改 `prisena-core`，`Cargo.lock` 只多 4 条依赖边〕 | 3：`suppaftp` 12.2.1、`lazy-regex` 3.6.2、`lazy-regex-proc_macros` 3.6.2〔实测：同法，`Cargo.lock` 新增 3 个包，rustls 新增 `log` 依赖〕 |
| 许可证 | 已在 Host 二进制中（rustls `Apache-2.0 OR ISC OR MIT`；tokio-rustls 与 rustls-pki-types `MIT OR Apache-2.0`；ring `Apache-2.0 AND ISC`） | 另加 suppaftp `MIT OR Apache-2.0`，lazy-regex 与 lazy-regex-proc_macros `MIT` |
| MSRV | 均满足应用下限 1.95 | suppaftp 1.88 |
| tokio 兼容 | tokio 1.53.1 | `tokio` feature，同一 tokio |
| 维护 | 自维护：约 1,470 行，原型已有 39 个单元与伪服务端测试 | 上游活跃，但主版本迭代快，可能需要补丁并持续同步 |
| 采用工作量 | 见第 5.1 节 | 见第 5.2 节 |

另一个注意点〔实现〕：工作区里 Delta 插件（Worker）为 rustls 打开了 `aws-lc-rs`，`cargo test --workspace` 等联合构建时两个 provider 同时启用。此时进程默认 provider 不唯一，`ClientConfig::builder()` 会 panic。两条路线都必须像原型那样用 `builder_with_provider` 显式传入 ring provider。

## 4. 推荐路线的形状（建议，未实现）

WP11a 的 Driver 放在 `crates/prisena-core/src/workspace_browser/driver/ftp/`，可以直接沿用原型已经验证的分工：

- `reply`：有界回复读取，并在 `AUTH TLS` 之后检查注入；
- `control`：类型状态 `PlainGreeting → Tls(…) → Session`，`USER`/`PASS` 只存在于 `Session::connect` 内部；
- `data`：EPSV/PASV（始终连接控制对端），数据 TLS 与等待 150 并发；
- `mlsd`：有界拆行与解析，名字保留原始字节；
- `evidence`：DataEnd、CompletenessBasis、按服务端识别截断提示，识别结果只能用于降级；
- `abort`：先关数据，再 ABOR，再用 NOOP 哨兵确认；按计划默认退役控制连接。

以下仍由设计和后续工作包决定，原型没有替代它们：OperationSlice、DispatchTicket、预算账户和 Quarantined，以及 WP11b 的凭证与证书信任 UI。

## 5. 采用需要的依赖政策工作

### 5.1 手写路线（推荐）

- 一个依赖 PR（执行计划第 5.2 节：同一时间只允许一个修改 `Cargo.lock` 的 PR）：在 `prisena-core` 的 `[dependencies]` 中直接声明 `rustls`（`default-features = false`，`ring`/`std`/`tls12`）、`tokio-rustls`（`default-features = false`，`ring`/`tls12`）、`rustls-pki-types`，固定为锁中的现有版本；需要 SHA-256 叶证书固定时再加 `ring`。预期 lock 变化只是 `prisena-core` 的依赖列表〔实测〕。
- 不需要 inventoried snapshot、根 patch 或新的源码检查：这些包已由 reqwest 链入 Host，许可证没有变化。`THIRD_PARTY_NOTICES.md` 目前不逐个列出 Rust crate，按现行做法无需修改。
- `format-host:check` 只限制引擎和 workspace 包，不会被影响；仍需跑一遍。
- 是否需要单独的依赖 ADR 由 owner 决定。若写，只需记录“直接依赖已在锁中的 rustls/tokio-rustls，显式使用 ring provider，不引入 FTP 库”。安全边界（D7 规则、类型状态、无降级）更适合由 WP11a/WP11b 的 ADR 或 FTP 指南记录。

### 5.2 若 owner 选择 suppaftp

- 按 checked reader 的做法，在 `third_party/suppaftp` 放置完整的 12.2.1 源码快照（crate 归档 SHA-256 为 `2b58fcf921745cca6f0127c9f822069947da8c6dbeff52e9004750bcc448171f`，对应 `.cargo_vcs_info.json` 中的提交 `18e0a88b`），附源码清单、精确补丁、原始 manifest 与许可证，以及独立的 locked `checks/`，并通过根 Cargo patch 选用。
- 至少需要以下补丁：
  - `finish()` 返回完成回复（代码与文字）；
  - ABOR 结算改为哨兵式，按服务端实际顺序读完回复；
  - 数据 TLS 握手与等待 150 并发；
  - 默认使用控制对端地址（或只允许 EPSV）；
  - 隐式模式发送 `PBSZ`/`PROT`；
  - 日志脱敏 `PASS`；
  - 路径参数接受原始字节。
- 新增 3 个包与 rustls/tokio-rustls 的 `logging` feature，需要按依赖政策评审，并处理许可证记录。
- 每次上游升级（近期大约每月一次主版本）都要重新核对快照与补丁。

## 6. 明文 FTP 的建议

**建议 v1 不支持明文 FTP，状态为 NotQualified；匿名明文浏览也不开放。** 理由：

1. **完成证据无法认证。** 明文数据通道只能以 TCP FIN 结束，路径上的任何攻击者都能截断、插入或删除列举行，客户端无从察觉。这样的结果最多是“未认证的 ServerReported”，比 FTPS 的最弱一档还弱。原型的分类器因此把明文数据通道的 EOF 判为 Unknown。
2. **一条明文路径会扩大误发凭证的面。** 类型状态目前保证凭证只能在 TLS 之后发送；加入明文匿名模式，就要增加第二套状态与 UI，以及“永远只发匿名口令”的测试矩阵。
3. **价值低。** 公共镜像大多已提供 HTTPS；需要凭证的私有 FTP 本来就必须使用 FTPS。

若将来确有匿名公共镜像的需求，可另立 profile：只允许 `anonymous`；不带任何凭证字段；UI 明示未加密、结果未认证；CompletenessBasis 固定为 Unknown 或“未认证的 ServerReported”；不能用于识别或读取。该 profile 需要 owner 另行决定。

## 7. 风险与未决问题

- **vsftpd 不可浏览。** 按 D7 默认（不提供 LIST 降级），vsftpd 一类没有 MLSD 的服务端将显示 NotQualified。是否允许 LIST 降级（需要按服务端解析 `ls -l` 格式，类型、时间和链接只能给出低置信度）由 owner 另行决定。
- **名字注入。** 名字中的换行可以伪造 MLSD 行（ProFTPD 的 ASCII 方式已经实际产生幻影条目），客户端无法在协议层识别。只能把 `client_skipped > 0` 作为警示，把覆盖保持为 ServerReported。
- **截断识别依赖英文提示**（Pure-FTPd `MSG_LS_TRUNCATED`）。本地化构建会漏判。识别结果只用于降级，不能用于升级。`N matches total` 也不是覆盖证明。
- **取消成本由服务端决定。** Pure-FTPd 在数据关闭后仍走完整个目录（1M 项约 3 s）才回复，结算期间连接与时间都应计入隔离额度（B12）。ProFTPD 1M 项一遍约 29 s，超出常见 Slice 期限。D8 需据此给 FTP 设定期限与部分覆盖的表达方式。
- **vsftpd 的 OOPS 以明文写在 TLS 控制连接上。** 客户端会把它当作协议损坏，并退役连接。这符合设计，但用户看到的原因只能是笼统的“协议错误”。
- **未测范围。** 主动模式（v1 不计划支持）、CCC、TLS 重协商、RSA 证书、证书轮换与过期、IPv6 服务端（只通过 [::1] 中继）、NAT、MLST 定点 probe（设计已定为 Ambiguous）、缺少 FEAT 的服务端、`OPTS UTF8`、向服务端发送非 UTF-8 路径参数、Windows IIS 与 FileZilla Server，以及先做 TLS 再发 150 的真实服务端（只用伪服务端测过）。
- **环境局限。** 测量值包含 Docker Desktop 的端口转发开销，只代表本机这一组样本。固定的 Alpine 包版本可能在镜像源更新后无法取得（Pure-FTPd 的源码包按哈希校验）。

## 8. 复现

```sh
cd spikes/storage-browser-ftp
./check.sh                                   # 离线：fmt、两种 feature 下的测试与 Clippy
./run.sh --remove-images --record results/<name>.json
```

`run.sh` 依次构建原型、生成一次性 CA/证书与随机口令（放在被忽略的 `work/` 下）、构建三个镜像、填充 fixture 卷、只在 127.0.0.1 上发布端口，然后运行矩阵与性能测量。最后在 `finally` 中删除容器、卷、证书与口令，并报告残留。本次记录运行的残留为：容器无、卷无。
