# SFTP / FTPS 文件读取资格与凭证委托（WP12 / D10）

日期：2026-10-31。lane：`wp12-read`。状态：**设计调研与推荐，已由协调者按 owner 2026-10-31 的授权委托（“全都排上，全都按你推荐的方式设计”）采纳为 [ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)**；不是已实现能力、依赖采用或 native 验收。

- **基线**：参考仓库 main `6b3373ea`（只读）；FTPS 部分以本地分支 `sb/wp11b-ftps-connections`（`b5248cf0`，修复轮中，内容会变）为准。WP11b 已于 2026-10-31 以 #937 合入 main（`893bc680`）；入库时没有按合入版本重新核对文中的行号。
- **未执行**：没有构建，没有运行容器 harness（容器名与端口由其他 Agent 占用）。需要实测的项写在第 11 节，由协调者另行安排。
- **配套文档**：[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md)；工作包卡片已并入[执行计划](storage-browser-execution-plan-20261029.md)第 4 节（WP12）。

## 0. 结论

**推荐设计（一句话）**：SFTP 与 FTPS 的第一个读取 profile 是**显式捕获副本（captured copy）**。用户对 SFTP/FTPS 上的 Parquet 文件选择 **Open Copy** 之后：

1. Host 复用已有 Driver 的传输与信任代码，按原 Binding 为这一次操作获取凭证，只建一条连接；
2. Host 把整个文件（≤ 512 MiB）**顺序**写入一个由它创建、并在写入任何字节之前就 unlink 的属主专用临时文件，传输前后对照协议所能给出的观察；
3. 成功后，Host 把只读描述符作为新的 `capturedCopy` 来源交给 Format Worker；
4. Open、Preview、Page detail 与只读 SQL 都读这份本地副本。

这一设计不新增 Reader 角色；Format Worker 不持有任何 SFTP/FTPS 凭证、pin 或端点权限。远程实时随机读的处理：SFTP 延后，并给出触发条件；FTPS 不资格化。

**关键要点**：

1. **读取进程是 Host，只做一次顺序捕获**。理由：
   - SSH/FTP 登录凭证的权能远超只读用途（shell、写入），不应交给有广域网络权限、解析不可信 Parquet 的 Format Worker；
   - 浏览阶段 Host 已经在用同一套协议客户端、同一份凭证连接同一个服务端；捕获只增加不解析的 body 字节，Host 的攻击面几乎不变；
   - HDFS 式 Reader 角色需要把秘密跨进程交付、处理 FTPS 动态数据端口的 confinement，还要依赖尚未完成的 Reader 基础设施，代价大、收益小。
2. **修订证明分两层**：
   - **副本自身**是强身份：内容 SHA-256，加上本地描述符的 dev/ino/size/mtime witness；Host 交付前已关闭唯一的写描述符。
   - **来源**只有观察性证据：传输前后 size 与 mtime 一致；SFTP 在 `size` 处读到 EOF；FTPS 需要 `close_notify` + 226，服务端给出 `unique` 时前后必须一致。
   - 标签明示局限：不证明传输期间来源未变，也不声称有来源快照。
3. **成本**：
   - 一次捕获只记一次连接尝试，一次顺序传输；FTPS 只开 1 条数据连接。
   - 之后的 Preview/SQL 不再联网、不取凭证、不占尝试预算，在 vault 锁定时照常可用。
   - 现有远程 Open 的 Page header 扫描按 1 MiB 块预读，对常见页大小已经接近读完整个文件（代码推断，第 4.1 节），因此捕获整文件的字节成本与“实时 Open”相当。
4. **FTPS 实时随机读不可行**：每个 range 都要新开 TLS 数据连接，并经过 ABOR 清理；而 ADR-0236 规定中止后退役控制连接，下一个 range 就要重新登录，受每 Connection 每分钟 4 次连接尝试的限制。
5. **SFTP 实时读延后**：每个 Preview/SQL Job 都要重新登录（4 次/分钟），跨 Job 只能比较 size 与秒级 mtime；而副本的一致性按构造成立。延后到三个条件同时成立时再评估（第 12 节）。
6. **wire 影响**：
   - 私有 proto 新增 `captured_copy` 来源 scope；
   - 插件声明的 `sources` 新增 `capturedCopy`，v1 只有 Parquet 声明；
   - `FormatJobProgressState` 新增 `copyingSource`；
   - `BrowserSourceRequest` 新增显式副本同意字段；`RemoteRootFacts` 新增 Root 的文件打开方式；
   - 冻结的 `contract.rs`/`wire.rs` 根类型不变，不需要 CR。
7. **新依赖与权限**：没有新依赖（`sha2`、`rustix` 已在 `prisena-core`），没有 Tauri capability/CSP 变化，也没有新的网络可达范围（Host 本来就连接这些端点，Worker 的网络 profile 不变）。

## 1. 问题

浏览器已经能只读浏览 SFTP（WP10b，#936 已合并）和 FTPS（WP11b，修复轮完成、即将合并），但还不能 Open 或读取文件：

- `crates/prisena-core/src/workspace_browser/application/open.rs:125-128` 对 SFTP Root 直接返回 `UnsupportedPath`；WP11b 分支把同一处改成 `state.remote_root.is_some()`，同样拒绝 FTPS。
- 前端在 `src/components/explorer/storageBrowserRows.ts:88-94` 不给 SFTP 行提供 Open，并用 `storageBrowser.summary.sftpNoOpen` 说明“opening files is not available yet”。

D10 的原问题见执行计划第 51 行：“SFTP/FTP 读取 profile 与凭证委托：是否需要类似 HDFS Reader 的独立角色”。WP12 是它的工作包（执行计划第 433 行）。本文回答：本地 Parquet 的 Open、之后的有界 Preview 和单文件只读 SQL，如何读取 SFTP/FTPS 上的文件。

## 2. 约束

| 约束 | 来源 | 对本设计的含义 |
| --- | --- | --- |
| 秘密只经 native sheet 进入 vault；不进 WebView DTO；锁定只阻止之后的获取，已签发的继续 | ADR-0152；AGENTS.md 的凭证政策；`docs/CREDENTIAL_VAULT.md` | 捕获时获取的材料用于本次操作，锁定不打断正在进行的捕获 |
| SFTP/FTPS 每个有限操作从原 Binding 获取材料，Mount 期间不保留秘密 | ADR-0240 第 7 项（`docs/decisions/0240-…md:102`）；ADR-0241 第 8 项（WP11b 分支 `0241-…md:201`） | 一次捕获就是一次有限操作：一次获取、一条连接 |
| 每 Connection 每分钟最多 4 次连接尝试，在 Authenticate 处计数；后台不能占最后一次 | ADR-0240 第 10 项（owner 接受）；ADR-0241 第 11 项；`workspace_browser/scheduler.rs:733-790`（WP11b 泛化为 `admit_fresh_connection_*`） | 实时读取模式下每个 Job 一次登录，会立刻撞上这个上限 |
| Host 拥有凭证与来源授权；Worker 执行 Session 的读取；Worker 是可信的第一方代码，但拷贝出去的凭证无法收回 | ADR-0140 第 68-74 行；SECURITY.md 第 452-454 行（“Each selected plugin's Worker owns its Sessions, source-body reads and Jobs”）、第 521-534 行 | Host 做捕获，是对这条信任模型表述的一个**有范围的细化**，必须写进 ADR 并同步 SECURITY.md（第 13 节） |
| 远程读插件的 Worker 获得 `system-network`：可以向任意地址发起连接 | ADR-0167 第 39-43 行 | 把 SSH 私钥或密码交给 Format Worker，等于交给一个能向任意地址外传的解码进程 |
| Namespace Driver 接口不含远程文件 body read；新的远程内容读取走显式获准的读取路径 | 完整设计第 43、50 行 | 捕获不进入 `NamespaceDriver`/`NamespaceWork`，而是单独的 Host 操作；ADR 需要把“SFTP/FTPS：Host 捕获 → Worker 本地描述符”加进获准路径 |
| FTP/SFTP：目录可用、offset 可用都不自动授予 live 读取资格；任何显式捕获副本模式另行定义，只能证明捕获产物 | 完整设计第 369 行；FTP 调研第 83 行；SFTP 调研第 60 行（“受控副本”） | 本设计就是这个“另行定义”，证据边界照此执行 |
| 已打开的 Session 保持原 Revision；保留结构不刷新、不重新标注、**不声称字节快照** | `docs/agents/inspection-contracts.md:512-520` | 副本只是**副本的**字节快照；标签不得暗示来源快照 |
| 本地来源由 Host 打开后交付描述符；Worker 用 `fstat` 的 Revision 做逐次读前读后检查 | ADR-0165；`docs/PLUGINS.md:1030-1062`；`prisena-model/src/lib.rs:89-111`（`FileWitness`） | 副本复用这条已在 native 上接受的本地读取路径 |
| Worker 校验本地来源路径必须是绝对规范路径 | `prisena-format-worker-runtime/src/source.rs:802-818` | 副本不能伪装成本地路径，需要新的来源形态和展示字段 |
| HDFS 拒绝整文件暂存和 Host body broker | ADR-0228 第 2 项；`docs/HDFS_REMOTE_READING.md:33,53` | 这是 HDFS 自己的选择，原因见第 5.3 节，不推广到 SFTP/FTPS，也不受本设计影响 |
| SFTP 单连接在 768 MiB / 50 min 之前结束（russh rekey 不复查 host key，R4） | ADR-0237 第 5 项；`driver/sftp/transport.rs:83-89` | 每次捕获的上限必须明显低于 768 MiB |
| FTPS 只走 TLS；PBSZ/PROT 在登录前；数据连接拨控制端 IP、复用控制会话；完成需要 `close_notify` + 226/250；取消路径是关数据连接 → ABOR → NOOP 哨兵，然后退役控制连接 | ADR-0236 第 4、5、7 项 | 捕获沿用这些规则；中止后退役控制连接，这使得按 range 读取不可行 |
| 没有决策不新增依赖；跨 WebView 的类型只在 Rust 定义；不放宽 Tauri capability | AGENTS.md | 本设计没有新依赖，也没有 capability 变化 |

## 3. 现状（代码与文档事实）

### 3.1 SFTP（main）

- **编解码只有浏览子集**：INIT、VERSION、CLOSE、LSTAT、OPENDIR、READDIR、REALPATH、STATUS、HANDLE、NAME、ATTRS（`driver/sftp/wire.rs:13-23`）；没有 OPEN(3)、READ(5)、FSTAT(8)、DATA(103)。`engine.rs:49-56` 的 `Op` 也只有这五种浏览操作。
- **模块注释已经预留读取**：“reads (WP12) would use their own channel/connection”（`driver/sftp/mod.rs:33-35`）。spike 实测发现跨 channel 的背压耦合（R2）：一个 channel 有 256 个 32 KiB READ 未消费时，同连接上浏览 channel 的 REALPATH 被阻塞 3 s。spike 的建议是“WP12 的读取最好用单独的连接”（`docs/research/storage-browser-sftp-library-spike-20261029.md:176-177,248,305`）。
- **已有吞吐参考**：同一连接上 16 个 32 KiB READ 在途，顺序读 64 MiB 用时 433 ms（回环，同一 spike 第 176 行），约 148 MiB/s。没有 WAN 数据。
- **传输限额原型值**：窗口 2 MiB、最大包 32 KiB、channel 队列 100 条（`transport.rs:118-129`）；协议限额：最大回复包 256 KiB、在途请求上限 64（`wire.rs:80-91`）。
- **每操作获取**：`begin_sftp_acquisition` 在 registry 锁内核对 Connection、Revision、Binding 与 trust epoch；有未决观察时返回 `TrustUnresolved`；返回的 pin 可能为 `None`（首次接触）（`connection_registry/sftp_access.rs:222-300`）。

### 3.2 FTPS（WP11b 分支）

- **控制命令**：FEAT（只识别 MLST）、MLST（Mounted Root Check 用）、EPSV/PASV、QUIT、AUTH TLS、PBSZ/PROT、USER/PASS（`driver/ftp/control.rs:259,357-377,501-533,535-580`）；没有 TYPE、SIZE、MDTM、REST、RETR。
- **数据传输**：`transfer.rs` 只处理 MLSD 的窗口化行流（`transfer.rs:1-80`）。
- **MLSD facts**：解析 `size`、`modify`（UTC，带精度）、`unique`。`unique` 映射为 `NativeObjectIdentity::ConnectionScoped`（`mlsd.rs:263-266`），符合 RFC 3659 §7.5.2：该映射至少在控制连接存续期内一致。
- **证书校验**：每个操作自建 leaf verifier，分控制和数据两种角色；数据连接必须出示与控制连接相同的 pin，否则报 `DataCertificateMismatch`（ADR-0241 第 5 项）。
- **首次接触**：不读 vault，Open 只在证书已信任之后才请求解锁（ADR-0241 第 5 项）。

### 3.3 Open 与 Worker 读取

- **Open 链路**：
  - `accept_browser_source`（`src-tauri/src/host.rs:1840-1890`）先做 `prepare_open`；S3 在这一步绑定 Session source authority，然后返回来源引用；
  - `dispatch_format_operation`（`host.rs:797-890`）对远程目标先要求 vault 就绪，然后准备并提交 Job。
- **S3 读取**：在 Worker 里完成。Worker 每个 Job 向 Host 申请新凭证（进入 `AwaitingCredentials`），用 `If-Match` 做条件 range 读，最后做 final witness 校验（`plugins/formats/parquet/native/src/source.rs:219-360`；`docs/S3_REMOTE_READING.md:390-430`）。
- **Parquet reader 的两种 backing**：`ReaderBacking::{Local, Remote}`（`source.rs:380-388`）。本地 backing 每次读前读后都检查打开的描述符的 witness（`source.rs:455-481`；`prisena-parquet/src/lib.rs:1019-1031` 的 `ensure_unchanged`）。
- **远程 Open 的预算**：`parquetOpen` 为 60 s、8192 个逻辑请求、512 MiB source bytes；`liveRead` 为 256 MiB；`query` 为 2 GiB（`docs/S3_REMOTE_READING.md:466-468`）。
- **本地来源的交付**：Host 在 Open 派发时打开并交付一次描述符（`crates/prisena-core/src/source_authority.rs:306-415`）；之后同一 Session 的 Job 都读这个描述符（`docs/PLUGINS.md:1056-1061`）。
- **私有 proto**：`SourceAuthority.scope` 目前只有 `local` 与 `remote`（`crates/prisena-format-plugin-contract/proto/format_worker.proto:201-207`）。
- **插件声明的 `sources`**：目前只有 `localFile`、`localDirectory`、`remote`（`docs/PLUGINS.md:686`）。九个插件中只有 Parquet 声明了 `remote`。

### 3.4 HDFS Reader

- ADR-0228 选定同一二进制的单 Job Reader 角色，Seatbelt 只放行精确的 NN/DN TCP 元组。
- `docs/HDFS_READER.md:43` 写明“application composition and native acceptance remain unfinished”；第 88-90 行写明“The current Job runtime deliberately rejects every Reader supply”。
- 已有的与来源无关的部分：`reader_range` 编解码、`source_range` 客户端（`crates/prisena-format-worker-runtime/src/source_range.rs`）、`reader_grant`（`crates/prisena-format-plugin-contract/src/reader_grant.rs`）。它们都没有接入应用。

## 4. 读取形状与成本

### 4.1 现有远程 Parquet Open 的读取量（代码推断）

远程 Open 调用 `capture_page_inventories_from_random_access`（`prisena-parquet/src/lib.rs:1501-1502`），逐个 Column Chunk 扫描 Page header：

- 当前 header 不在缓冲区内时，就读 `min(1 MiB, chunk 剩余)` 一块（`inspection.rs:55` 的 `RANDOM_ACCESS_PAGE_SCAN_BLOCK_BYTES = 1 MiB`；`inspection.rs:3042-3050`），并且逐个 await。
- 常见写入器的默认页大小约为 1 MiB（parquet-rs `data_page_size_limit`、parquet-mr 的 page size）。每读一块就覆盖下一个页的大部分数据，所以 Open 的 source bytes 约等于 `min(文件大小, 页数 × 1 MiB)`。
- **推论**：对常见文件，远程 Open 已经近似读完整个文件，并受 512 MiB `parquetOpen` 预算限制。也就是说，“实时读取只读元数据”这个直觉对 Prisena 的 Open 并不成立。
- **待测**：第 11 节 M1，以及验收 B-R29。

### 4.2 SFTP

- **捕获（顺序）**：
  - 建连约 8–10 RTT（估算，未实测：TCP、版本交换、KEX、NEWKEYS、service、auth、channel、subsystem、INIT）；
  - 每次请求一个 READ，长度 S，在途 W 个，吞吐约为 `min(带宽, W·S/RTT, SSH 窗口/RTT)`；
  - 以 S = 32 KiB 为例：W = 32（1 MiB 在途）时，50 ms RTT 约 20 MiB/s，200 ms 约 5 MiB/s；W = 64（2 MiB，等于现有窗口）时翻倍；
  - 在途回复字节不能超过 russh channel 队列（100 × 32 KiB = 3.2 MiB）和窗口（2 MiB），这是 R2/R3 的约束（ADR-0237 第 8 项）；
  - OpenSSH 服务端单次 READ 的上限是 `SFTP_MAX_READ_LENGTH = SFTP_MAX_MSG_LENGTH − 1024`，并通过 `limits@openssh.com` 报告（OpenSSH `sftp-server.c` 的 `process_read` 与 `process_extended_limits`；PROTOCOL §4.8：“Clients should not attempt to exceed these limits”）。
- **实时 range**：range 本身很便宜（同一 handle 上流水线 READ，请求按序处理：filexfer-02 §6.1 “MUST process requests relating to the same file in the order in which they are received”）。但每个 Preview 窗口、Page detail、Page bytes、Query 都是独立的 Job：
  - 按 ADR-0240，每个 Job 都要重新获取凭证、重新登录，各占一次连接尝试；
  - 连续翻 5 个 Preview 窗口就会撞上每分钟 4 次的上限，而这个上限是 owner 接受的规则；
  - 跨 Job 重新 OPEN 路径时，只能比较 size 与 mtime（SFTP v3 的 mtime 是 uint32 秒，filexfer-02 §5），同大小、同秒的替换无法发现。

### 4.3 FTPS

- **捕获（顺序）**：以下 RTT 数均为估算，未实测。控制连接建连并登录约 6–8 RTT；TYPE I、MLST、SIZE 约 3 RTT；EPSV、数据 TCP、TLS 会话恢复、RETR/150 约 4 RTT；然后单流传输；之后 226、MLST、QUIT。只需要 1 条数据连接。
- **实时 range**：每个 range 至少要走 EPSV、TCP、TLS 恢复、REST、RETR/150，再用“关数据连接 + ABOR + 回复 + NOOP 哨兵”中止，共约 7 个以上 RTT。
  - ADR-0236 第 7 项规定中止后**退役**控制连接，所以下一个 range 要重新建连、TLS 握手、登录，并再占一次连接尝试。
  - 改用“读到 EOF 再停”则每个 range 的读取量是 O(文件剩余长度)。
  - 以 4.1 节的 Open 为例，300 MiB 文件大约要 300 个 range：仅 RTT 一项就超过 100 s（50 ms RTT），还需要约 300 次登录。
  - **结论**：FTPS 实时随机读不资格化。
  - REST STREAM 只指定下一次传输跳过多少字节（RFC 3659 §5.3），没有终点，也不带版本条件。

### 4.4 一句话对比

| 维度 | 捕获副本 | SFTP 实时 | FTPS 实时 |
| --- | --- | --- | --- |
| Open 的字节 | 文件大小 | 约等于文件大小（4.1 推断） | 同左，另加每个 range 的中止损耗 |
| 登录次数 | 每次 Open 1 次 | 每个 Job 1 次 | 每个 range 1 次 |
| Preview/SQL | 本地、零网络 | 每次都是远程 Job | 不可行 |
| Open、Preview、SQL 之间的一致性 | 同一份字节，按构造一致 | 跨 Job 只比较 size + 秒级 mtime | — |
| vault 锁定后 | 已打开的副本照常可用 | 后续 Job 失败 | — |

## 5. 方案比较

### 5.1 候选

| 方案 | 凭证所在 | 主要问题 | 结论 |
| --- | --- | --- | --- |
| A：Worker 持委托凭证（S3 式，ADR-0140） | Format Worker | 登录凭证进入有 `system-network` 的解码进程；Worker 要链接 russh 和 FTPS 客户端，需要把 Driver 代码（含测试约 2 万行；入库核对：`893bc680` 上约 2.5 万行）从 `prisena-core` 抽成 leaf crate；FTPS 按 range 读不可行；每个 Job 一次登录 | 否决 |
| B：独立 Reader 角色（HDFS 式，ADR-0228） | 单 Job Reader 进程 | 秘密跨进程交付；FTPS 数据端口由 EPSV 动态给出，Seatbelt 只能放行“控制端 IP 加任意端口”，这一点也未资格化；依赖未完成的 Reader supply、cross-role funding 和 final receipt；Host 本来就持有全部秘密，安全增益只针对“攻破 body 传输中的协议客户端”，而浏览期间同样的协议客户端仍在 Host | v1 否决；触发条件见第 12 节 |
| C：Host 实时 range 代理（经 range channel 给 Worker） | Host | Query 期间 Host 持续中转 body；range channel 尚未接入应用；每个 Job 一次登录；跨 Job 修订较弱；违反“Host 不中转 range”的方向（ADR-0140 取代了 ADR-0136 的 host-proxied 规则） | v1 否决 |
| **D：Host 捕获副本 → Worker 本地描述符** | **Host** | 整文件传输；本地临时存储；需要新的来源形态 | **推荐** |
| E：下载到用户目录，再按本地文件 Open | Host | 留下由用户管理的持久副本（隐私）；Session 会被标成本地文件，失去来源标签；需要保存对话框 | 否决 |
| F：内存捕获 | Host → Worker | 512 MiB 级别的 RSS 同时出现在两个进程；Worker 还需要新的内存 backing | 否决 |

### 5.2 为什么选 Host

1. **凭证不扩散**：
   - vault 解锁后，主密钥本来就在 Host 进程；SFTP/FTPS 的秘密在 Host 里按操作解码、用完即丢（ADR-0240/0241）。
   - D 方案不新增任何秘密接收方；A 方案让 Worker 收到可以登录 shell 的凭证；B 方案让每个读取 Job 多一个接收方。
2. **攻击面增量最小**：
   - 浏览时，Host 已经对同一服务端运行 russh/rustls 和 Prisena 自己的 SFTP/FTP 解析器；
   - 捕获只多出两类输入：SFTP 的 DATA 帧（id 加一个带长度的字符串，长度在分配前检查）和 FTPS 的原始数据字节（只做 TLS 解密）；
   - 这些字节写入文件并参与哈希，**Host 不解析其内容**（Host 保持 engine-free）；
   - 对比 HDFS：HDFS 的 Host 从不连接 DataNode，block 协议、checksum、GSS 包装都是新的权限面，所以 ADR-0228 选了 Reader。
3. **代码复用**：捕获直接使用 `driver/sftp/transport.rs` 的连接与信任判定、`engine.rs` 的按 request id 归属、清理票据与 Quarantined 计费，以及 `driver/ftp/` 的控制/数据状态机，不需要把 Driver 抽成 Worker 可以链接的 crate。
4. **Worker 不变**：Worker 读本地描述符，网络 profile 与 confinement 都不变（ADR-0167）。副本走的是已在 native 上验收的本地读取路径。
5. **按 Job 登录与弱跨 Job 修订一起消失**：Preview、SQL 都是本地读取。

### 5.3 为什么 HDFS 的“禁止整文件暂存”不适用

- HDFS 文件常常是多 GB 到 TB，暂存不现实；SFTP/FTPS v1 设 512 MiB 上限，更大的文件明确拒绝。按 4.1 节，这与 S3 远程 Open 的实际可达范围大体相当。
- HDFS 有 fileId 和带 GS 的 block 向量，可以做跨 Job 的观察见证校验（ADR-0226）；SFTP/FTPS 只有 size 加 mtime，实时读的跨 Job 修订比副本弱。
- FTPS 的 range 成本使实时读不可行，SFTP 的按 Job 登录规则使实时读体验很差。

## 6. 推荐设计

### 6.1 profile 与范围

两个 profile：`sftp-captured-copy-v1` 与 `ftps-captured-copy-v1`。共同范围：

- 只在 opt-in Storage Browser 路径上（`PRISENA_STORAGE_BROWSER=1`，WP-F 之后成为默认）提供；旧路径上的 SFTP/FTPS 行保持只读，不提供 Open。入库说明：按协调者的裁定，WP-F 切换默认路径之后，SFTP/FTPS（连同 Open Copy）在默认路径上仍不开放，或放在单独的显式开关之后，直到 WP10b、WP11b 各自的 native 验收通过（执行计划的 WP-F 卡）。
- 目标是已激活 Root 下的**一个普通文件**；选择意图只接受 `CurrentNameBinding`（打开此位置当前的对象）。`SameObservedObject` 一律拒绝：SFTP v3 没有对象身份，FTP 的 `unique` 只在浏览用的那条控制连接内有效。
- 只有声明了 `capturedCopy` 来源的插件可以接收副本；v1 只有 Parquet 声明。目录与表（Delta/Iceberg/Hudi/Paimon）、Open As、断点续传、跨 Window 共享副本都不在范围内。
- 前置条件：Connection 的 host key/证书 pin 已经确认，捕获不做首次接触；文件大小可知且不超过上限；能取得修改时间。

分阶段：

| 阶段 | 内容 | 新代码 | 验收重点 |
| --- | --- | --- | --- |
| R1 | Open（捕获 + Parquet Open） | 捕获内核、SFTP/FTPS 捕获、`capturedCopy` 来源形态、Parquet 来源标签、Explorer 入口、Open Job 的预提交阶段 | B-R1–B-R18、B-R20–B-R26 |
| R2 | Preview、Page detail、Page bytes | 不需要新的读取代码，只需核对标签 | B-R19、B-R24 |
| R3 | 单文件只读 SQL | 不需要新的读取代码，只需核对 Run Evidence 的来源标签 | B-R19、B-R24 |
| R4（延后） | SFTP 实时句柄 profile | 另立 ADR | 第 12 节的触发条件 |
| — | FTPS 实时 range | 不资格化 | — |

R2 和 R3 都读本地副本，复用已验收的本地路径。它们分阶段，是为了分开**验收与标签核对**，不是为了分开实现。

### 6.2 捕获流程

```mermaid
sequenceDiagram
  participant UI as Explorer / Opening Tab
  participant H as Host（prisena-core + src-tauri）
  participant S as SFTP/FTPS 服务端
  participant W as Format Worker（Parquet）
  UI->>H: accept_browser_source(CurrentNameBinding, copy 同意)
  H->>H: prepare_open：Root 当前、文件、声明 capturedCopy、保留捕获授权
  UI->>H: dispatch_format_operation(Open)
  H->>H: vault 就绪（显式手势可解锁）→ 并发槽位预留 → submitted
  H->>S: 获取材料 + 记一次连接尝试 + 连接（pin 校验）+ 登录
  H->>S: 前观察（LSTAT/OPEN/FSTAT 或 TYPE I/MLST/SIZE）
  H->>H: 按观察到的 size 预留配额与磁盘空间（不足则拒绝，零数据字节）
  S-->>H: body 字节（顺序或流水线）
  H->>H: 按偏移写入已 unlink 的副本、按序 SHA-256、progress(copyingSource)
  H->>S: 后观察（READ@size=EOF、FSTAT、LSTAT 或 226+close_notify、MLST/SIZE）、CLOSE/QUIT
  H->>H: 关闭写描述符；复核 Binding、撤销、取消；fstat 副本
  H->>W: 提交 Open Job：captured_copy scope（只读描述符 + 非秘密来源）
  W->>W: 本地 Parquet Open（descriptor witness）→ 发布 Session
  W-->>UI: completed（Document 带 captured copy 来源）
```

**SFTP 步骤**（每一步都在 Slice 的时限、字节和清理额度内执行，复用 Driver 的票据机制）：

1. 获取材料：`begin_sftp_acquisition` → `resolve`。pin 必须是 `Some`；为 `None`（首次接触）时拒绝，提示去 Connections 核对。
2. 在 Authenticate 处调用 `admit_sftp_login(account, ForegroundDirect, now)`，记一次连接尝试。
3. 建一条**专用于读取**的新 SSH 连接（不复用浏览连接，见 R2），算法列表与 pin 判定和浏览相同，然后打开一个 SFTP channel。
4. `LSTAT(path)`：必须是普通文件（`S_IFREG`），并带 size 与 mtime。symlink、目录或特殊文件直接拒绝，不发 OPEN。
5. `OPEN(path, SSH_FXF_READ, attrs = {})` 得到 handle，再 `FSTAT(handle)`：类型为普通文件，size 与 mtime 都必须等于第 4 步的值，否则失败。这一步降低了 LSTAT 与 OPEN 之间名字被换掉的风险，但不能消除；OpenSSH 的 `process_open` 用 `open(2)` 且不带 `O_NOFOLLOW`。
6. 按观察到的 size 检查上限，并预留进程配额与磁盘空间（可用空间下限、可选的 `F_PREALLOCATE`）。任何一项不满足，就在传输数据字节之前拒绝；已打开的 handle 照常 CLOSE。
7. 流水线 READ：从 0 到 size，每个请求长度为 S，在途 W 个。
   - 回复按 request id 归属，并允许乱序到达（filexfer-02 §7）；
   - 按偏移 `pwrite`；SHA-256 按偏移顺序推进，乱序到达的回复在已预留的在途窗口内缓冲；
   - 中途出现短读，就按剩余部分补发 READ，补读次数有上限并计数；
   - 在 `size` 之前收到 EOF STATUS，说明文件变短，判为变化；
   - 每传 64 MiB，流水线插入一次 `FSTAT(handle)`，早发现早失败。
8. 再发一次 `READ(offset = size)`：必须得到 `SSH_FX_EOF`，否则说明文件变长，判为变化。
9. `FSTAT(handle)` 的 size 与 mtime 必须等于前观察；然后 `CLOSE(handle)`，等待 STATUS OK。
10. 再做一次 `LSTAT(path)`：名字仍指向普通文件，且 size、mtime 与第 4 步相同。这只说明名字绑定看起来没变，不证明身份。
11. 按 Driver 的现有顺序清理：退役 channel（先发 EOF）、断开连接、join 任务。

**FTPS 步骤**：

1. 获取材料：`begin_ftps_acquisition`（WP11b）。返回的 pin 必须等于本操作 verifier 使用的 pin。在 Authenticate 处调用 `admit_ftps_attempt`。
2. 新建控制连接：显式或隐式 TLS，PBSZ 0 / PROT P，然后 USER/PASS（ADR-0236 第 2 项）。
3. `TYPE I` 必须返回 200。SIZE 的结果依赖 TYPE（RFC 3659 §4：“the exact number of octets … would be transmitted”），所以先设 TYPE。
4. `MLST path`：要求 `type=file`，并带 `modify`、`size`，有 `unique` 时一并记录（RFC 3659 §7.1：fact 行经控制连接返回）。FEAT 列出 SIZE 时再发 `SIZE path`，得到精确长度。
   - 没有 SIZE 时，`size` fact 只是近似值（RFC 3659 §7.5.7），只用来预检上限，长度依据记为 `streamEnd`。
   - 既没有 `modify`，MDTM 也不可用时，拒绝（`captureWitnessUnavailable`）。
   - 按 SIZE（没有 SIZE 时按 `size` fact）检查上限，并预留配额与磁盘空间。没有 SIZE 时按单次上限保守预留，完成后再缩减到实际字节数。不满足就在打开数据连接之前拒绝，然后 QUIT。
5. EPSV，数据连接拨控制端 IP，在同一个 verifier 下恢复控制会话，数据证书必须等于 pin（ADR-0236 第 4 项；ADR-0241 第 5 项）。
6. `RETR path`：不发 REST，从 0 开始。单流读取，按序哈希并写入；计数超过 SIZE（或上限）立即失败。
7. 结束判定与 MLSD 相同：先收到 TLS `close_notify`，然后 EOF，再收到 226/250（ADR-0236 第 5 项）。只有 TCP FIN、426/451 或其他回复都不算完成。字节数必须等于 SIZE（若有）。
8. 再做一次 `MLST path`（以及 `SIZE`，若可用）：size 与 modify 必须一致；前后都有 `unique` 时也必须一致（同一控制连接内有效，RFC 3659 §7.5.2）。
9. QUIT。

### 6.3 修订证明与变化检测

| 时点 | SFTP | FTPS | 失败结果 |
| --- | --- | --- | --- |
| 读取前 | LSTAT 为普通文件；OPEN 后 FSTAT 与 LSTAT 的 size/mtime 一致；size ≤ 上限 | TYPE I；MLST 为 file，并带 size/modify（以及 unique）；SIZE 精确（若有） | 不传输任何数据字节 |
| 每个范围（传输中） | 按 id 归属；DATA 长度 ≤ 请求长度；短读有界补读；size 之前 EOF 即失败；每 64 MiB 一次 FSTAT | 字节计数不超过 SIZE 或上限；TLS 记录完整 | 停止，作废副本 |
| 读取后 | 在 size 处 READ 得到 EOF；FSTAT 一致；CLOSE 返回 OK；LSTAT 一致；总字节 = size | 先 `close_notify` 再 EOF，然后 226/250；字节 = SIZE（或 `streamEnd` 依据）；MLST/SIZE 一致，unique 一致 | 不交付 |
| 交付前 | Job 未取消；owner 存活；Binding（Revision、Binding、trust epoch）仍是当前的；没有撤销；配额租约有效；Worker epoch 就绪 | 同左 | `connectionChanged` / `revoked` / `canceled` |
| Session 期间（Open/Preview/SQL） | Worker 现有的本地描述符 witness：每次读前读后、最终都检查 dev/ino/size/mtime | 同左 | 现有 `sourceChanged`（理论上不会发生：唯一的写描述符已关闭，名字也已 unlink） |

**witness 记录**（非秘密、有界，进入私有 proto 与 Document）：

- 协议与端点展示（`host:port`）、Mount 路径与相对路径的展示字节；
- 前后观察：size、修改时间（含精度：SFTP 为秒，FTPS 取 MLST 的精度）、类型；FTPS 另记 unique 是否一致；
- 字节数、长度依据（`exact` / `streamEnd`）、内容 SHA-256；
- 捕获开始与结束时间；
- 计数：请求数、短读次数、数据连接数；
- 列表中看到的 size/mtime 与捕获时的值是否不同。

**已知不可检测的情况**（必须写进标签与文档）：

- 传输期间发生了同大小、同一秒内的原地改写（SFTP v3 的 mtime 只有秒；FTPS 的精度取决于服务端）；
- 服务端的 handle 语义不是 POSIX（例如网关型服务端），读到新旧字节混合，而 size 与 mtime 恰好一致；
- 名字在两次观察之间被替换成大小、时间相同的另一个文件。

### 6.4 显式捕获副本模式与证据边界

需要这个模式：它就是 v1 的读取 profile，而不是附加选项。“显式”体现在三处：

1. **用户主动选择**：动作名为 **Open Copy**（SFTP/FTPS 行上没有普通的 Open），附带副本上限说明；请求里带 `copy` 同意字段，native 端核对。
2. **过程可见**：Opening Tab 显示“正在从服务器复制 N / M MB”，可以取消。
3. **证据可见**：Document 的访问标签是“Copy · SFTP”或“Copy · FTPS”。来源事实包括：复制自 `sftp://host:port/path`、复制时间、内容 SHA-256、服务端修改时间（注明精度）、执行过哪些检查；局限说明为“只证明收到的字节；不能证明复制期间服务端文件未变，也不代表服务端当前内容”。

**能证明**：

- 副本的字节就是这次经过 pin 认证的通道收到的字节；
- 副本在 Session 期间不变；
- Open、Preview、Page detail、SQL 的结果都来自同一份字节，相互一致。

**不能证明**：

- 来源在传输期间未变（只有观察性的前后检查）；
- 副本与服务端当前内容相同；
- 原子性或来源快照；
- 路径的 containment：SFTP OPEN 会跟随 symlink，FTP 只有字符串路径，限制与浏览相同。

**Revision 字段**：`source_revision = "sha256:<hex>"`，这是副本的内容身份。Run Evidence 与 Query revision 由此派生。保留的结构仍按 inspection-contracts 的规则显示旧 Revision 标签。

### 6.5 副本的存储、生命周期与配额

- **目录**：每用户临时目录下一个属主专用的 0700 目录。创建方式参考 `crates/prisena-format-plugin-host/src/scratch_directory.rs`：逐级 no-follow，校验 uid、mode 与 dev/ino。启动时，在拿到 settings 生命周期锁之后清掉其中所有残留项；正常情况下只可能有崩溃留下的零长度文件。
- **文件**：
  - 用 `openat(dir, 随机名, O_CREAT|O_EXCL|O_RDWR|O_NOFOLLOW|O_CLOEXEC, 0600)` 创建，再 `openat(dir, 同名, O_RDONLY|O_NOFOLLOW|O_CLOEXEC)` 打开只读副本，两次 `fstat` 的 dev/ino 必须相同；
  - **在写入任何字节之前**就 `unlinkat`，并检查 `nlink == 0`；之后磁盘上没有任何带名字的用户数据。进程崩溃时，内核关闭描述符并回收 inode，不留残余；
  - 支持时用 `F_PREALLOCATE` 预分配；不支持则依赖可用空间下限，写入中遇到 ENOSPC 判为 `captureDiskSpace`。
- **交付**：
  - 成功后 Host 关闭写描述符，再对只读描述符做 `fstat`，确认 size 等于期望值；
  - 按 ADR-0165/0216 的 Submit-owned rights 把只读描述符交给 Worker，然后 Host 关闭自己持有的副本；
  - 从此只有 Worker 的 Session 持有描述符。
- **释放**：
  - Session 释放（最后一个 File/Run 引用）后，Worker 释放来源；Host 收到 release 确认或 Worker epoch 结束时释放配额；
  - 实际的磁盘块在最后一个描述符关闭时回收（排队任务或别名可能稍晚一点）；
  - 可用空间下限每次都对卷的实际剩余空间（`fstatvfs`）检查，所以配额是记账值，而下限反映真实空间。
- **没有持久化**：
  - 不跨进程，不做缓存；Copy Again 重新捕获；
  - 不做静态加密，依赖 FileVault；Worker 的 Query spill 本来也明文写 scratch；
  - 每用户临时目录默认不被 Time Machine 备份；文件已 unlink，不进入 Spotlight（推断，第 11 节 M5 核验）。

### 6.6 凭证、信任与撤销

- **获取**：
  - 一次捕获只获取一次材料、建一条连接、记一次前台连接尝试；
  - Open Copy 是显式手势：`target_requires_vault` 对 SFTP/FTPS 副本目标返回 true，需要时弹出 vault 解锁 sheet；
  - FTPS 首次接触不读 vault，直接拒绝并提示去 Connections 核对证书。
- **锁定**：vault 锁定只阻止之后的获取；已签发的材料让捕获继续完成（AGENTS.md 与 ADR-0152 的规则）。已经发布的副本 Session 不需要凭证，锁定期间 Preview/SQL 照常可用。
- **撤销或删除 Connection**：
  - 正在进行的捕获被要求停止（StopReason::Revoked），迟到的完成被拒收；
  - 已发布的副本 Session 不绑定远程撤销，继续可读，因为它不使用任何远程权限；这与 S3 文档第 264-265 行的“Retained zero-source-I/O evidence can remain readable”一致；
  - Copy Again 被拒。
- **编辑 Connection 或 trust epoch 变化**：
  - SFTP/FTPS 不保留旧 Revision，获取要求请求的 Revision 等于当前值（`sftp_access.rs:234-240`）；
  - 已签发的捕获可以传完，但**交付前**复核 Binding 失败时不发布（`connectionChanged`）。这样不会采用在已被取代的信任决定下认证得到的字节，比浏览的“Root 重绑定”更严格；
  - Copy Again 被拒，提示从当前 Root 打开。
- **Worker 拿不到的东西**：凭证、pin、端点权限、用户名，都不进入 Worker；WebView 也只看到展示用的 `host:port` 与路径。

### 6.7 Job 生命周期与进度

- 捕获是 Open Job 的一个 **Host 拥有的预提交阶段**，发生在提交给 Worker 之前，不占 Worker 的 Job 槽（openConcurrency）。
- 不采用另一种做法：让 Worker 的 Job 像 `AwaitingCredentials` 那样等 Host 供应副本。那样整个传输期间都会占着 Worker 槽。
- 事件：
  - 先发 `submitted`，然后发 `progress { state: copyingSource, completed, total }`（字节，精确十进制，限流为每秒最多 4 次）；
  - 提交 Worker 之后沿用现有事件；
  - 捕获失败发 `failed {code, subject}`，取消发 `canceled`。
- 取消：Job 在 `copyingSource` 状态下收到取消，就停止捕获，按 6.10 节清理。Window 关闭、撤销、应用退出也走同一条停止路径。
- 时限：捕获的 wall 与 Worker Open 的 `openDeadlineSeconds` 分开计算。
- 调度：捕获运行在独立的小型运行时上（2 个线程），从不占用 Tauri 主线程；写入使用不超过 256 KiB 的 `pwrite`，队列有界。B23 的同类要求见 B-R27。

### 6.8 Explorer 入口与文案

文案属于 UI，最终写进 CHANGELOG 与相应文档。以下为推荐：

- **Root 摘要**：SFTP/FTPS 的 `…NoOpen`（“opening files is not available yet”）改为“files open as a temporary copy on this Mac (up to 512 MB)”；保留“same-name replacements are not detected”与“each refresh signs in again”。
- **行动作**：
  - 已激活且 pin 已确认的 SFTP/FTPS Root 下，声明扩展名匹配、且所选插件声明了 `capturedCopy` 的文件行，提供 **Open Copy**，附说明“Copies {size} to a temporary file on this Mac, then opens the copy”；
  - 双击或 Enter 等同于 Open Copy：行与摘要都已说明这是副本，过程中可以取消，大小受上限约束；
  - 如果 native 验收发现误触大文件的问题，可以加一个“超过 64 MiB 时只聚焦并显示 Open Copy 动作”的阈值，作为备选；
  - 超过上限的行禁用该动作，原因为“Larger than the 512 MB copy limit”；目录行不提供 Open。
- **Opening Tab**：“Copying from {server}… {done} of {total}”，完成后显示“Opening copy…”。
- **File Tab**：访问标签为 “Copy · SFTP” / “Copy · FTPS”；Source 事实见 6.4 节。原来的“Open Latest Revision”改为 **Copy Again**：通过保留的捕获授权重新捕获。
- **focusOrOpen**：键为（Connection、Mount、相对路径）加上捕获时的 size/mtime。列表中看到的 size/mtime 与已有副本一致就聚焦已有 Tab，否则新建捕获。
- **失败文案**：见第 9 节。i18n 只在自己的前缀下追加：`storageBrowser.copy.*`、`connections.sftp.*`、`connections.ftps.*`。

### 6.9 wire 影响

| 层 | 改动 | 方式 |
| --- | --- | --- |
| WebView（host_api，生成类型） | `RemoteRootFacts` 新增 `fileOpen: { kind: "direct" } \| { kind: "copy", limitBytes } \| { kind: "none" }`；`BrowserSourceRequest` 新增 `copy?: { limitBytes }`，前端回显它展示的上限，native 核对 Root profile 与当前上限，S3/Local 请求携带此字段即拒绝；`FormatJobProgressState` 新增 `copyingSource`；新增失败码（ASCII，≤ 96 字节） | Rust 定义，然后 `bun run wire:write`；**不改** `workspace_browser/contract.rs`/`wire.rs`，不需要 CR |
| 私有 Host↔Worker gRPC | `format_worker.proto` 的 `SourceAuthority.scope` 新增 `CapturedCopySourceAuthority captured_copy = 4`，内容为描述符 ticket 和非秘密来源（协议、端点展示、路径展示、size、SHA-256、服务端修改时间与精度、捕获时间、检查依据、长度依据）；字段与集合都有上限 | 重新固定 proto 描述符哈希；是否升级 `WORKER_PROTOCOL_VERSION` 按现有规则处理（BUILD_ID 已能发现混用的契约） |
| Worker runtime | `AdapterSourceAuthority::captured_copy_file()` 返回描述符和 `CapturedCopyProvenance`；描述符读取与本地文件相同 | 新 API |
| 插件声明 | `sources` 新增 `capturedCopy`；声明 schema 升到 v11；Parquet 声明它；Host 准入时拒绝未声明的插件 | `bun run format-plugins:write` |
| Parquet 插件 | `SessionSource::CapturedCopy`；概览来源变体；Document 来源事实；重新录制 Browser Mock | 插件私有类型 |
| 不出现在 WebView 的内容 | 副本文件路径、描述符、凭证、pin 原文、用户名以外的认证材料 | — |

### 6.10 取消与清理

采用完整设计第 10 节的状态机（Running → Stopping → Draining → Settled 或 Quarantined），访问派发与清理派发分开。

1. **停止**的触发：
   - Job 取消；
   - Window 关闭；
   - Connection 撤销或删除；
   - 超时或超限；
   - 应用退出。
   停止在本地立即生效：不再派发新的 READ、RETR 或写入，迟到的结果一律不提交。vault 锁定**不**触发停止。
2. **SFTP 清理**：沿用 Driver 的票据机制，每一步都在自己票据的期限、调用与字节额度内执行（ADR-0237 第 7 项）：
   1. 收齐已派发 READ 的回复，丢弃其数据；
   2. `CLOSE(handle)` 并等待 STATUS；
   3. 先发 EOF 再退役 channel；
   4. 断开连接，join 任务。
   - 服务端无响应或额度用尽时，本地结束连接，不再发送任何报文；
   - 未退出的任务与 permit 进入 Quarantined，继续计费；
   - 达到隔离上限后，暂停**该 Connection** 的新工作。
3. **FTPS 清理**：完全沿用 ADR-0236 第 7 项：
   1. 关闭数据连接，不发 `close_notify`；
   2. 发 `ABOR`，读回复直到 2xx/5xx（最多 4 条）；
   3. 等 `NOOP` 返回 200 作为哨兵（最多再 4 条）；
   4. 按步骤状态决定发 `QUIT` 或直接退役；控制连接不复用。
   - Pure-FTPd 在中止时可能先做完剩余工作再回复，这段清理时间计入隔离预算。
4. **副本处置**：失败或取消时关闭 Host 持有的写、读描述符。文件早已 unlink，inode 随即被回收，配额同步归还。此时 Worker 还没有拿到描述符。
5. **交付之后**：副本属于 Worker Session。Session 释放后由 Worker 释放来源；Host 在收到确认或 Worker epoch 结束时归还配额。没有确认就继续计费，不提前归零。
6. **崩溃**：
   - Host 崩溃时，内核关闭它的描述符；Worker 在控制通道 EOF 后退出。
   - Worker 崩溃时，副本描述符随进程关闭；Host 按 epoch 丢失归还配额。
   - 两种情况都不留下带名字的文件；启动时的清理只针对“创建与 unlink 之间”崩溃留下的零长度项。

## 7. 安全与隐私分析

| 威胁 | 处理 |
| --- | --- |
| 恶意或已被攻陷的服务端发送畸形 SSH/SFTP/FTP/TLS 数据 | 解析由 Host 里已用于浏览的协议客户端完成；DATA 帧长度在分配前检查（`engine.rs` 已有的测量后再解码规则）；FTP 数据流按配额截断；body 不解析；Parquet 解析在受 confinement 的 Worker 中进行 |
| 恶意 Parquet 攻破 Worker 解码器 | 攻击者只能拿到副本字节，这本来就在 Worker 手里；拿不到 SSH/FTPS 凭证。对比 A 方案：能拿到可登录 shell 的凭证，还能利用 `system-network` 外传 |
| 本机其他进程读取副本 | 0700 目录，unlink 后没有名字，只有持有描述符的进程能读；同用户的调试器或 root 在信任模型之内（SECURITY.md：单一可信本地用户） |
| 数据落盘的隐私 | 临时、无名、生命周期等于 Session；没有 FileVault 时没有静态加密；UI 披露“临时本地副本” |
| 磁盘耗尽 | 单次上限、进程配额、可用空间下限、预分配（可选）；配额在传输前预留 |
| 降级 | 沿用浏览规则：没有明文 FTP、PROT C、LIST，SFTP 算法列表不变 |
| 信任绕过 | 捕获前必须已有确认过的 pin；捕获不做首次接触；交付前复核 trust epoch |
| 账户锁定或服务端 DoS | 每次捕获只记一次连接尝试（4 次/分钟，后台不能占最后一次）；每个 Binding 最多 1 个捕获，进程最多 2 个；不自动重试 |
| 路径越界 | 客户端无法保证 containment，与浏览相同；LSTAT/FSTAT 一致性与 MLST unique 只能提高检测率；文档明示 |
| 服务端可见的副作用 | 捕获会更新服务端 atime，并出现在服务端的传输日志里；这是用户显式发起的动作，文档披露。浏览本身仍然不打开文件 |
| 秘密泄露到日志或 WebView | 沿用 PSSH/PFTP 的 zeroizing owner 与 redaction；新增 wire 字段都不含秘密；B-R24 做 wire 测试 |

## 8. 有界性与预算

下表是 D8 风格的提议值，按授权委托采纳，WP-P 的测量可以修正：

| 轴 | 值 | 依据 |
| --- | --- | --- |
| 单次捕获字节上限 | 512 MiB | 对齐 S3 `parquetOpen` 的 512 MiB source bytes；低于 SFTP 单连接 768 MiB 的 rekey 安全上限 |
| 进程内存活副本总配额 | 2 GiB | 与 Browser 进程级账户的上限同量级 |
| 并发捕获 | 进程 2 个，每个 Binding 1 个 | 占用每 Binding 的操作 permit（FTPS 每 Binding 2 个，ADR-0241 第 11 项），浏览与捕获合计不超过 |
| 可用空间下限 | 预留之后仍有 ≥ 2 GiB | 避免把卷填满 |
| 捕获 wall | 10 min；另受 `REKEY_SAFE_WALL` 50 min 约束 | 512 MiB 在 1 MiB/s 下约 8.5 min |
| 无活动超时 | 沿用传输层的 60 s | `transport.rs:118-129` |
| SFTP READ 长度、在途数 | 32 KiB；在途 32（1 MiB），测量后可到 64（2 MiB） | 受窗口 2 MiB 与 channel 队列 3.2 MiB 约束；服务端 `limits@openssh.com` 的 max-read-length 只会进一步收窄 |
| SFTP 中途 FSTAT | 每 64 MiB 一次 | 早失败 |
| SFTP 短读补读 | 每个请求最多 4 次，总计 1024 次 | 防止服务端拖延 |
| FTPS 读缓冲 | 256 KiB | 单流 |
| 单次捕获的已付费内存 | ≤ 8 MiB（在途窗口、乱序缓冲、写队列） | 计入 Browser 进程级 scheduler 账户 |
| 进度事件 | 每秒最多 4 次 | IPC 有界 |
| 连接尝试 | 每次捕获 1 次前台尝试 | ADR-0240/0241 |
| 数据连接（FTPS） | 每次捕获 1 条 | 4.3 节 |

## 9. 失败与恢复

| 情况 | 结果码（建议） | 用户看到 | 恢复 |
| --- | --- | --- | --- |
| vault 锁定 | `vaultCanceled` / `credentialUnavailable` | 解锁 sheet；取消则说明未复制 | 解锁后重试 |
| 首次接触或 key/证书变化 | `trustChanged` | 去 Connections 核对 | 确认后重试 |
| 连接尝试用尽 | `limit`（requests） | “每个 Connection 每分钟最多 4 次连接尝试” | 一分钟后重试 |
| 超过上限、大小或时间不可得 | `captureTooLarge` / `captureSizeUnavailable` / `captureWitnessUnavailable` | 说明原因 | 不支持（profile 限制） |
| 空间、配额或并发不足 | `captureDiskSpace` / `captureQuota` / `captureBusy` | 说明原因 | 关闭副本或释放空间 |
| 不是普通文件 | `captureNotRegularFile` | 说明原因 | — |
| SFTP NO_SUCH_FILE / FTP 550 | `sourceUnavailable` | “不存在或无权访问”，两者无法区分（RFC 959；ADR-0240 第 9 项） | 刷新目录 |
| PERMISSION_DENIED | `sourceAccessDenied` | 说明原因 | — |
| 复制期间来源变化 | `sourceChangedDuringCapture` | “复制期间服务器上的文件被修改，请重试” | 用户显式重试 |
| 截断、426/451、证书不匹配、协议错误 | `captureIncomplete` / `tlsListingNotQualified` / `protocol` | 说明原因 | 不自动重试 |
| 网络失败或超时 | `endpointUnavailable` / `captureDeadline` | 说明原因 | 用户显式重试 |
| 撤销、删除、编辑 | `revoked` / `connectionChanged` | 说明原因 | 从当前 Root 打开 |
| 取消 | `canceled` | — | — |
| 无法及时清理 | Quarantined，继续计费 | 达到上限时暂停该 Connection 的新工作 | 实际 join 之后恢复 |
| 不是有效的 Parquet | 沿用 `parquetCaptureFailed` | 沿用现有文案 | — |
| Host 或 Worker 崩溃 | Job 失败 / `workerLost` | 沿用现有文案 | 没有残留文件 |

## 10. 验收场景与证据类别

证据类别：**设计正确性**（脚本服务端的单元测试或性质测试）、**协议库证明**（容器 OpenSSH 10.3p1，Pure-FTPd 1.0.54，ProFTPD 1.3.9c）、**原生验收**（owner，WKWebView）、**性能**。四类不能互相替代；Browser Mock 只证明展示。

| ID | 场景 | 必须观察到 | 证据类别 |
| --- | --- | --- | --- |
| B-R1 | SFTP 正常捕获（≤ 上限的 Parquet） | Open 成功；只有一次连接尝试；SHA-256 与服务端 `sha256sum` 一致；Worker 收到的私有 supply 没有任何凭证；Document 显示 captured copy 来源 | 协议库、原生 |
| B-R2 | FTPS 正常捕获（Pure-FTPd、ProFTPD；vsftpd 无 MLSD，不可浏览，不在列） | 一条控制连接、一条数据连接；数据 TLS 恢复控制会话且证书等于 pin；`close_notify` + 226；MLST 前后一致；SIZE 精确 | 协议库、原生 |
| B-R3 | 捕获期间追加、截断、改变 mtime 的原地改写、rename-over | `sourceChangedDuringCapture`；没有 Session；副本 inode 被回收，配额归零 | 设计正确性、协议库 |
| B-R4 | 同大小，用 `touch -r` 恢复 mtime 的原地改写 | 捕获成功，并如实标注观察性依据；UI 与文档都不声称来源未变 | 协议库（标签断言） |
| B-R5 | LSTAT 与 OPEN 之间名字被换成 symlink 或另一个文件 | FSTAT 与 LSTAT 不一致时失败；恰好一致的情形作为已知限制记录 | 设计正确性 |
| B-R6 | 路径是 symlink、目录或特殊文件 | 拒绝，不发 OPEN/RETR | 设计正确性、协议库 |
| B-R7 | 超过上限、size 不可得、缺 mtime/modify | 传输前拒绝，数据字节为零 | 设计正确性 |
| B-R8 | 可用空间低于下限、配额满、并发已满 | 传输前拒绝；关闭一个副本 Session 后可以再开 | 设计正确性、原生 |
| B-R9 | SFTP 乱序 DATA、中途短读、size 之前 EOF、在 size 处读到数据 | 按偏移放置、按序哈希；短读有界补读；提前 EOF 与文件变长都失败 | 设计正确性 |
| B-R10 | FTPS 只有 TCP FIN 没有 `close_notify`；数据结束后 426/451；字节多于 SIZE | 都不算完成，都失败 | 设计正确性、协议库 |
| B-R11 | FTPS 数据证书不等于 pin | `DataCertificateMismatch`；副本作废 | 设计正确性 |
| B-R12 | SFTP 取消：慢网络（netem）、服务端被 SIGSTOP、清理额度耗尽 | 收齐回复 → CLOSE → STATUS → 退役 → 断开；超时则退役，未退出的工作进入 Quarantined 继续计费；副本被回收；迟到完成被拒 | 设计正确性、协议库 |
| B-R13 | FTPS 取消 | 关数据连接 → ABOR → NOOP 哨兵 → QUIT 或退役（ADR-0236）；覆盖各服务端的回复顺序；清理时间计入隔离预算 | 协议库 |
| B-R14 | 捕获中撤销或删除 Connection | 捕获停止并被拒收；已发布的副本 Session 仍可读；Copy Again 被拒 | 设计正确性、原生 |
| B-R15 | 捕获中编辑 Connection，或 trust epoch 变化 | 已签发的材料传完，但交付前复核失败，不发布（`connectionChanged`） | 设计正确性 |
| B-R16 | vault 锁定时点 Open Copy；捕获中锁定；锁定期间使用副本 Session | 弹出显式解锁 sheet；捕获继续完成；Preview/SQL 正常，不请求凭证 | 原生 |
| B-R17 | host key 或证书变化、首次接触 | 捕获前拒绝，不发送用户名或密码；FTPS 首次接触不读 vault；可经 Connections 核对 | 设计正确性、协议库 |
| B-R18 | 连接尝试预算 | 捕获作为前台记 1 次；当分钟已用满 4 次时拒绝并给出预算文案；后台校准不能占最后一次 | 设计正确性 |
| B-R19 | 副本上的 Preview、Page detail、Page bytes、SQL | 没有网络连接，没有凭证获取（Host ledger 与服务端日志为证）；结果与把同一份字节作为本地文件打开的 oracle 相同 | 原生、设计正确性 |
| B-R20 | 捕获中 kill -9 Host；Worker 持有副本时崩溃 | 没有带名字的残留文件；`df` 显示空间回收；Worker epoch 丢失后 Host 释放配额 | 原生（外部观察） |
| B-R21 | 关闭 Session；Worker 不确认释放 | 前者释放配额；后者配额继续计费，不提前归零 | 设计正确性 |
| B-R22 | rekey | 捕获字节低于 `REKEY_SAFE_BYTES`；服务端主动 rekey（OpenSSH `RekeyLimit`）时操作以 Protocol 失败，没有部分 Session | 设计正确性、协议库 |
| B-R23 | Explorer | 只有已激活、pin 已确认的 SFTP/FTPS Root 下的 Parquet 文件行有 Open Copy；超限行禁用并说明原因；目录没有 Open；`SameObservedObject` 被拒；system/light/dark、最小窗口、键盘都检查 | 原生 |
| B-R24 | 来源标签与泄露 | Document 概览、Source Revision 页、Preview、Run Tab Evidence 一致显示 captured copy、检查项与精度、局限；任何 WebView 类型、日志、诊断都没有副本路径、凭证或 pin 原文 | 设计正确性（wire 测试）、原生 |
| B-R25 | 未声明 `capturedCopy` 的插件（例如开发用 ORC 插件与 `.orc` 文件） | 不提供 Open Copy；native 拒绝 | 设计正确性 |
| B-R26 | Copy Again | 来源变化后得到一个摘要不同的新 Session，旧 Session 不变；Connection 编辑之后被拒，并提示从当前 Root 打开 | 原生 |
| B-R27 | Host 响应性 | 两个 512 MiB 捕获并发时，其他 Window 的命令与 Explorer 操作仍然及时响应（B23 的同类要求） | 性能、原生 |
| B-R28 | 吞吐 | 64/256/512 MiB × RTT 0/50/200 ms × 在途 8/16/32/64：吞吐、Host CPU、峰值 RSS 增量；与 OpenSSH `sftp`、lftp 基线对比；FTPS 同样测量 | 性能 |
| B-R29 | 现有远程 Open 的读取量 | 用代表性文件（demo、TPC-H 生成、8 MiB 页）测 source bytes 与文件大小之比，验证 4.1 节的推断与 512 MiB 上限 | 性能（fixture） |
| B-R30 | FTPS 服务端不支持 SIZE | 长度依据为 `streamEnd`，MLST size 只用于上限预检；结果如实标注 | 设计正确性、协议库 |

## 11. 需要实测的项

| 项 | 测什么 | 怎么测 | 由谁安排 |
| --- | --- | --- | --- |
| M1 | 远程 Open 的 source bytes 与文件大小之比（B-R29） | 在 `prisena-parquet` 的单元测试里用计数 `ParquetRandomAccess` 包装本地 fixture：demo、TPC-H SF0.1/1（默认页）、8 MiB 页；或者用本地假 S3 端点 | 不需要容器，任一实现 Agent |
| M2 | SFTP 捕获吞吐、CPU、RSS 与 RTT、在途数的关系（B-R28） | `spikes/storage-browser-sftp/run.sh --driver` 新增 `capture-*` 场景，用现有的 `tc` netem 加延迟；基线用容器内 OpenSSH `sftp -R` | 协调者（容器独占） |
| M3 | FTPS 捕获吞吐、数据 TLS 恢复、大 RETR 的 ABOR 时序 | `spikes/storage-browser-ftp/run.sh` 新增场景（Pure-FTPd、ProFTPD） | 协调者 |
| M4 | 并发捕获期间 Host 的响应性（B-R27） | native 运行两个 512 MiB 捕获，测其他 Window 命令的延迟与主线程卡顿 | owner native 或协调者 |
| M5 | 崩溃后空间回收、TMPDIR 是否被 Time Machine 与 Spotlight 排除 | `kill -9` 前后看 `df`；`tmutil isexcluded $TMPDIR`；检查 `mdfind` | 协调者 |
| M6 | 捕获期间变化的矩阵（B-R3、B-R4、B-R5） | 容器内并发脚本：`dd conv=notrunc` 原地改写、追加、截断、`mv` rename-over、`touch -r` | 协调者 |

## 12. 被否决与延后的方案，以及重新评估条件

- **D10：是否需要类似 HDFS Reader 的独立角色？v1 不需要**（理由见 5.1、5.2 节）。满足下列任一条件时重新评估：
  - 增加实时 range 读取（R4）；
  - 项目决定把所有协议客户端（包括浏览）移出 Host，作为一个独立的网络隔离项目，那时捕获随之迁移；
  - 出现一类协议客户端漏洞，使 body 传输的风险明显高于浏览；
  - 通用 Reader 角色已在 HDFS 轨道上通过 native 资格化，复用成本显著下降。
- **R4：SFTP 实时句柄 profile（延后）**。三个条件同时成立时另立 ADR：
  - (a) 有实测需求：真实文件经常超过副本上限，或者文件的页远大于 1 MiB、Open 只读文件很小一部分；
  - (b) owner 通过新 ADR 放宽按操作认证（例如 Session 范围的读取连接，每个 Job 仍做授权复核），或者调整连接尝试预算；
  - (c) range 通道（`source_range`/`reader_grant`）已接入应用并完成资格化。
  - 草案：
    - **witness**：size + mtime，外加 footer 锚点摘要（重读末尾 8 字节与 footer，与保留的 SHA-256 比较）；
    - **每个 Job**：新连接 → STAT/OPEN/FSTAT，与保留的 witness 比较，并核对 footer 锚点；
    - **每个 range**：经同一 handle READ，读后插入 FSTAT 作为 fence，fence 通过之后才交付；
    - **最终**：FSTAT 加 footer 锚点；
    - **标签**：“observed size/mtime + footer anchor”，弱于 Local/S3/HDFS。
- **FTPS 实时 range：不资格化**。重新评估的条件是出现带终点与版本条件的标准化 range 检索（目前没有 RFC），或者服务端提供被采纳的版本/校验扩展。
- **其他否决项**：
  - 服务端摘要扩展（FTP `HASH`、SFTP `check-file`）：不可移植，而且仍然依赖信任服务端；可以作为未来的可选证据轴。
  - 断点续传（REST、偏移续读）：两段传输之间的连续性无法证明。
  - 跨 Window 共享副本：属于跨 owner 共享（完整设计第 11 节）。
  - 传输前的尾部 magic 预检：会把格式知识放进 Host，而且 FTPS 上代价高；以后可以改为由声明驱动的预检。
  - 静态加密：需要 Worker 新增解密 backing，而 Query spill 也是明文。

## 13. 与已接受约束的冲突声明

依据 domain.md 的 “Flag decision conflicts”：

1. **ADR-0140 与 SECURITY.md 的信任模型**（“Worker owns source-body reads”、“the Worker alone reads object bodies”，SECURITY.md:452-454,521-534）。
   - ADR-0242 为 SFTP/FTPS 的 captured-copy profile 增加一个有范围的例外：Host 一次性顺序搬运字节，不解析，不中转 range，不在 Session 之外缓存；所有格式读取仍由 Worker 执行。
   - 实现 PR 需要给 ADR-0140 加状态前言（partial refinement），并更新 SECURITY.md。
2. **完整设计第 43、50 行**：Namespace Driver 接口不变（捕获不是 `NamespaceWork`）；获准的读取路径新增“SFTP/FTPS：Host 捕获 → Worker 本地描述符”。
3. **inspection-contracts 的“不声称字节快照”**：只对副本声称字节快照，标签明确说明这不是来源快照。
4. **HDFS（ADR-0226/0228）与 S3 文档的“不做整对象暂存”**：分别是两个来源自己的范围规则，本设计不改动它们，副本也不是 S3 的 fallback。
5. **执行计划**：“不在本计划范围内：SFTP/FTP 的文件读取（D10、WP12）”（第 35 行）按授权委托改为已排期；§1 范围矩阵与 §8.1 读取 profile 一行由协调者更新。

## 14. 来源

- **仓库**（`6b3373ea`，FTPS 部分为 `sb/wp11b-ftps-connections`）：上文引用的文件与行号；ADR-0140、0152、0165、0167、0216、0226、0228、0235–0241；`docs/S3_REMOTE_READING.md`、`docs/HDFS_READER.md`、`docs/HDFS_REMOTE_READING.md`、`docs/CREDENTIAL_VAULT.md`、`docs/agents/inspection-contracts.md`、`docs/PLUGINS.md`、`SECURITY.md`；完整设计、执行计划；SFTP/FTP 调研、两个库 spike、SFTP Driver 验证记录；map issue #912（2026-10-31 的排期评论）。
- **外部规范**：
  - [draft-ietf-secsh-filexfer-02](https://www.ietf.org/archive/id/draft-ietf-secsh-filexfer-02.txt) §3、§5、§6.1、§6.3、§6.4、§6.8、§7；
  - [OpenSSH PROTOCOL](https://github.com/openssh/openssh-portable/blob/master/PROTOCOL) §4.8 `limits@openssh.com`；
  - [OpenSSH sftp-server.c](https://github.com/openssh/openssh-portable/blob/master/sftp-server.c) 的 `process_read`、`process_open`、`process_extended_limits`；
  - [RFC 3659](https://www.rfc-editor.org/rfc/rfc3659.html) §2.3、§4、§5.3、§7.1、§7.5.2、§7.5.7；
  - [RFC 4217](https://www.rfc-editor.org/rfc/rfc4217.html) §9、§10.2；
  - [RFC 959](https://www.rfc-editor.org/rfc/rfc959.html) §4.1.3（ABOR，426 后接 226）、§4.2.1（550）。
  - 以上均于 2026-10-31 查阅；`master` 页面是查阅时的内容。
