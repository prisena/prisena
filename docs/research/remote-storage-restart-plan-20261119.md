# 远端存储重启计划：普通 HDFS 集群与存储访问层（2026-11-19）

> 本文记录所有者 2026-11-19 的决定和据此排出的阶段。下文的现状以当天
> 的决策基线为准。当前实现进度见[存储访问层](../ARCHITECTURE.md#storage-access-layer)。
> 决策本身见
> [ADR-0297](../decisions/0297-target-stock-hdfs-clusters-and-follow-their-protection.md)、
> [ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md)、
> [ADR-0299](../decisions/0299-bound-remote-reads-by-operation-envelopes-and-process-limits.md)。
> SFTP 和 FTPS 的容器与原生验收见[验收记录](../LOCAL_ACCEPTANCE.md#sftp-and-ftps-storage-access-acceptance)。
> 两种协议均采用[每操作一条连接](../STORAGE_BROWSER.md#sftp-and-ftps-connection-lifetime)。

## 1. 所有者的决定

2026-11-19，所有者在同一次对话里做出三项决定，原话如下：

1. “HDFS的目标是普通集群，如果原生集群没加密就不要求额外保护”。
2. “可以改进程级的”，回应的建议是：远端读取改用进程或 Job 级的粗粒度预算，
   不再逐字节记账。
3. “可以”，回应的建议是：恢复任何远端协议之前，先建一个存储访问层，同时提供
   列目录、stat、按范围读，共用一套会话、凭据和预算。

随后所有者对第 9 节的 11 项回复“全部按推荐”。这 11 项按推荐接受；所有者没有
逐条看过，可以更正。

保持不变的范围：原生 `hdfs://` 协议、Kerberos、不用 WebHDFS 或网关、不做整
文件下载来代替范围读（[#752](https://github.com/prisena/prisena/issues/752)）、
自己实现协议 Driver、只读。

## 2. 为什么暂停，卡在哪里

远端存储的全部工作在 `remote-storage-development`（`4b1d1a6a8`），2026-11-16
由 [ADR-0293](../decisions/0293-maintain-local-filesystem-on-main.md) 暂停。

| 环节 | 暂停时的状态 |
| --- | --- |
| Kerberos 取票、NameNode RPC、Connection Check | 已在自有 fixture 上原生验证 |
| 目录浏览 | 手动、opt-in；自动刷新是未合并的草稿 #984 |
| 打开一个 Parquet 文件（Stage F） | #986 已合并；后续草稿 #989 未收敛 |
| Preview、SQL、打包 | 未开始 |

根因有四个：

- **保护策略排除了普通集群。** 两条链路只接受 enctype 20 的 GSSAPI 加密，
  需要运维安装打过补丁的 DataNode 和受控 JDK（ADR-0224、0225、0230、0231）。
- **凭据不缓存。** 每次 Check、每展开一个目录都重新做一次 AS+TGS，申请的票据
  有效期是 60 秒。
- **每个读取 Job 一个受限的 Reader 进程**（ADR-0228）。macOS 的 Seatbelt 不能
  按 IP 和端口放行，后来改成由 Host 拨号再传递 socket。
- **逐字节的“原始资金”记账。** 为此修改了 13 个第三方 crate。#986 历时 9 天、
  100 个提交；签名包重测一再失败在记账、退役顺序和为记账而改的传输上，而
  fixture 每次都记录到同样的 31 次 DataNode 读取（243,936 字节）成功。

统一浏览层只统一了列目录。暂停时 Parquet 插件声明五种 source，对应四套读取
机制；表格式插件只支持本地目录。

## 3. 目标与非目标

HDFS 主线的目标：在未打补丁的 Hadoop 3.x 集群上浏览目录，并对单个 Parquet
文件完成 Open、Preview 和只读 SQL。

| 范围 | 主线支持 | 之后或不做 |
| --- | --- | --- |
| 集群 | Apache Hadoop 3.x 原版；单 NameNode 或 HA 双 NameNode | ViewFS 不做；Router 联邦按普通 NameNode 对待，不单独验证 |
| 认证 | Kerberos（keytab）和 SIMPLE | 密码登录、系统票据缓存放到之后 |
| NameNode 保护 | 跟随 `hadoop.rpc.protection`：只认证、完整性、加密 | |
| DataNode 保护 | 跟随集群：无保护、SASL 认证、完整性、加密 | |
| Kerberos 加密类型 | 17、18、19、20 | RC4、DES 不支持 |
| 文件 | 普通副本文件；多 DataNode，副本失败时换下一个 | 纠删码文件、加密区：识别并明确拒绝 |
| 操作 | 浏览、Open、Preview、单文件只读 SQL | 远端表格式在访问层稳定后做；写入不做 |
| 其他协议 | | S3、SFTP、FTPS 经同一访问层陆续恢复 |
| 平台 | macOS Apple Silicon | 其他平台不做 |

## 4. HDFS：跟随集群的认证与保护

集群侧选项取自 Hadoop 官方的
[Secure Mode 文档](https://hadoop.apache.org/docs/stable/hadoop-project-dist/hadoop-common/SecureMode.html)
（3.3.5 版）。

| 环节 | 集群侧配置 | 客户端做法 |
| --- | --- | --- |
| 认证 | `hadoop.security.authentication`：`simple` 或 `kerberos` | 连接时由 NameNode 告知。SIMPLE 只带用户名；Kerberos 走 SASL GSSAPI |
| NameNode 保护 | `hadoop.rpc.protection`：`authentication`、`integrity`、`privacy` | 接受 NameNode 提供的档位，取其中最强的 |
| DataNode 保护 | 无（未启用安全，或用特权端口）；`dfs.data.transfer.protection` 的三档；`dfs.encrypt.data.transfer` 加 3DES、RC4 或 AES | 用 block token 做 SASL DIGEST-MD5 握手，按 DataNode 提供的档位取最强；集群配置了 AES 时协商 AES/CTR |
| Kerberos 加密类型 | 由 KDC 和 keytab 决定 | 接受四种 AES 类型。只需要 NameNode 的服务票据；原版 DataNode 的数据传输用 block token |
| DataNode 地址 | NameNode 随块位置返回 | 直接使用，可选改用主机名；逐个映射改为可选 |

Connection Check 和 Session 的来源信息如实显示协商结果。每个 Connection 有
“最低保护要求”，默认跟随集群。细则见 ADR-0297。

### 现有客户端的差距

行号指 `remote-storage-development`（`4b1d1a6a8`）；`71f2d41a1` 上的同名文件
是恢复的来源，行号可能不同。

| 部件 | 现状 | 需要的改动 |
| --- | --- | --- |
| Kerberos 加密类型 | 17 到 20 的算法都已实现（`third_party/krb5/src/kdf.rs`）；只允许 20 是 `prisena-enctype20-kdc` feature 和若干策略检查 | 放开策略；`prisena-hdfs-nn/src/mechanism.rs` 里两处按类型 20 写死的长度常量改为按类型计算 |
| 取票 | 仅 keytab、仅 TCP、仅同域；每次操作重新取票（`connection_registry/hdfs_access.rs`） | 增加会话内复用 |
| NameNode 认证 | 只有 Kerberos；连接前导永远带 SASL 字节（`prisena-hdfs-nn/src/transport.rs`） | 增加 SIMPLE 路径 |
| NameNode 保护 | 只能跑加密档，拒绝不含加密的提议（`mechanism.rs`） | 增加只认证和完整性两档的收发路径；完整性封装的算法 provider 已有 |
| NameNode 调用 | getListing、getFileInfo、getLocatedFileInfo | 增加 getServerDefaults；加密密钥模式还需要 getDataEncryptionKey。文件观察仍用 getLocatedFileInfo |
| NameNode 高可用 | 单 NameNode，无重试，不识别 Standby | 增加多地址和 Standby 切换 |
| DataNode 握手 | 只会定制的 GSS 握手（`prisena-hdfs-dn/src/transport.rs`） | 新写：无 SASL、block token 的 DIGEST-MD5、AES/CTR 协商、加密密钥模式 |
| DataNode 读块 | 请求、响应校验、分包、CRC 校验、回执都已实现（`packet.rs`、`checksum.rs`） | 把底下的 GSS 记录层抽象出来，接到新的握手上 |
| block token | 要求密码恰好 32 字节；fixture 特意配成 HmacSHA256 来满足 | 去掉这条限制 |
| 连接配置 | 必填 KDC、单 NameNode、逐个 DataNode 映射、单一保护预设（`prisena-hdfs-contract/src/connection.rs`） | 新的配置版本：认证方式、NameNode 列表、最低保护要求；映射改为可选 |
| 记账参数 | 传输入口带泛型的 `Funding` 参数；crate 内测试已有 `Permit = ()` 的空实现 | 绑定到一个简单的字节预算，不必重写 |

新写的部分集中在 DataNode 的原版握手。它需要 MD5 和 3DES 的实现，属于新增
依赖，要单独做一次依赖决策；RC4 等真实集群需要时再加。

## 5. 存储访问层

访问层是 Host 里的一个不含查询引擎的 crate：每个 Connection Revision 一个
会话，浏览核心经它列目录和 stat，Format Worker 经它按范围读。

```text
Host 进程                                   Format Worker 进程
  浏览核心 ──list、stat──┐                     读取与查询引擎
  Open 与 Job 调度 ──────┤                     （无凭据、无网络）
                        ▼                            ▲
                  存储访问层 ◀────── 范围通道 ────────┘
                  （会话、三种能力、预算）
                        │
              Local · S3 · HDFS · SFTP · FTPS
                        │
                    远端服务
```

- **会话。** 每个 Connection Revision、Credential Binding 和信任纪元一个，持有
  连接和协商出的保护方式。首次使用时建立，空闲 10 分钟后关闭。
  - 只有 HDFS 在会话里保留凭据（Kerberos 票据）。SFTP、FTPS 不保留任何密钥：
    每条新连接从 Vault 读取登录材料，会话只保留已认证的连接（ADR-0240 第 7
    条、ADR-0241 第 8 条不变）。S3 的取凭据方式留到它的阶段再定。
  - 每个操作在使用共享连接之前，仍然检查原始 Binding、信任纪元和撤销状态。
  - Vault 锁定会关闭所有会话：丢弃可复用的凭据，关闭空闲连接；正在服务已受理
    Job 的连接随 Job 结束。之后的操作需要先解锁。
  - 连接只在上一个操作干净结束后复用；失败、取消或协议状态存疑时关闭。
  - **按协议启用。** HDFS 在第一段就复用连接。SFTP、FTPS 先保持每个操作一条
    连接，到它们的阶段验证后再启用：SFTP 要确认 ADR-0237 第 8 条的 russh 缓解
    措施仍然成立（每条连接一个通道、密钥重协商之前换连接、R1 的会话条目泄漏
    有界）；FTPS 要给出 ADR-0236 要求的证明。
- **绑定的源。** 一个文件加上它的 Revision Witness，在 Open 时确定。
- **范围通道。** 每个读取 Job 一条，经描述符通道交给 Worker。请求是偏移和
  长度，单次最多 8 MiB，允许并发；关闭通道就是取消。
- **授权仍然分开。** 浏览一个 Root 不产生读取权限；读取只来自一次明确的 Open。

不适合随机读的协议（如 FTPS）由访问层顺序读完整个文件，写入已删除名字的本地
临时文件，把只读描述符交给 Worker。这就是 ADR-0242 的整份副本，改由同一层产生。
SFTP 默认仍用整份副本，范围读按 ADR-0242 的重访条件再启用。

### Worker 一侧已有的基础

- `ParquetRandomAccess`（`crates/prisena-parquet/src/lib.rs`）只有 `len` 和
  `read_range`。Preview、Page detail、Page bytes 和 SQL 今天都经它读取。
- `main` 的 Worker 协议保留着描述符通道（fd 201）和 `JobRequest.reader_range`
  字段。Worker 一端目前一律拒绝，Host 一端没有发送代码。
- 现有范围帧（`prisena-format-plugin-contract/src/reader_range.rs`）是为
  Reader 写的：帧头 468 字节，带 12 个 HDFS 关联字段，请求严格串行，只接到了
  Open。需要出新版本：允许并发，关联信息简化为 Job 与源的绑定。
- Open 今天直接同步读本地描述符。远端 Open 走范围读取；S3 在 `71f2d41a1`
  上已有这条路（`ReaderBacking::Remote`），可以参照。
- 表插件读目录用的 SDK 接口 `SourceAccess` 只有一个本地实现
  （`crates/prisena-plugin-sdk/src/local_table.rs`），远端目录可以作为第二个实现。

### 与浏览核心的关系

观察核心和契约不动。各 Driver 的准备步骤从“每次操作重新认证”改为“向访问层
借用会话”。暂停时只有 S3 复用连接；SFTP、FTPS、HDFS 都是每次操作新建连接
并登录。

HDFS 的“每个 Slice 一个目录”和目录上限（10,000 条检查、5,000 条可见）暂时不变。
会话复用去掉了这条规则昂贵的原因，即每个 Slice 一次登录。跨批续传需要修订
ADR-0235 的 HDFS 声明，留到 HDFS 浏览恢复后按测量决定；它不在已接受的 11 项里。

预算见 ADR-0299。浏览核心自己的预算（`workspace_browser/policy.rs`）不变。

## 6. 代码处置

新工作在 `main` 上进行。远端模块从 #986 之前的最后一个提交 `71f2d41a1`
（2026-11-05）按需恢复；`remote-storage-development` 留作档案，不合回。

依据：`main` 的 Host 与 Worker 架构基本就是 #986 之前的样子。相对
`71f2d41a1`，`workspace_browser` 的差异是 +119/−66,473 行（少掉的是远端
Driver）；`prisena-format-worker-runtime` 是 +778/−4,220 行，少掉的是远端与 Reader
代码；`prisena-format-plugin-host` 和 `-contract` 只有小改动。为记账而修改的传输层已在暂停时移出 `main`。

| 类别 | 内容 |
| --- | --- |
| 恢复 | Connection 注册表与设置、Connections 界面、Credential Vault；S3、SFTP、FTPS、HDFS 的浏览 Driver；`prisena-hdfs-auth`、`-nn`、`-dn`、`-contract` 和 Kerberos provider；Docker fixture |
| 改造 | HDFS 客户端（第 4 节）；各 Driver 的准备步骤；Worker 的范围帧 |
| 新写 | 访问层 crate；DataNode 原版握手；SIMPLE 认证；NameNode 高可用 |
| 不恢复 | Reader 角色及其启动、沙箱、凭据供给与回执；资金账本与结算；`prisena-hdfs-mapped-storage`；`prisena-hdfs-file-observation` 里的付费拷贝层（解码器保留）；#986 与 #989 的传输层改动和 13 个被修改的第三方 crate |
| 关闭 | 草稿 #984、#989 |

文档方面：`HDFS_REMOTE_READING.md`、`HDFS_CONNECTIONS.md` 在实现对应阶段时
重写；`HDFS_READER.md`、`HDFS_ACCOUNTING.md`、`HDFS_CONTROLLED_DATANODE.md`、
`HDFS_IMPLEMENTATION_PLAN.md` 届时移入 `docs/research` 作历史。在那之前，
这六份文档的开头标注了方向已被取代。

## 7. 分阶段计划

第一站是未启用 Kerberos 的 SIMPLE 集群：它不需要 Vault、取票和任何握手，
能最快证明访问层和范围通道是通的。

| 阶段 | 交付 | 退出标准 | 规模 |
| --- | --- | --- | --- |
| 决策与清理 | ADR-0297 到 0299；关闭 #984、#989；更新方向说明 | 记录合并 | 小 |
| 访问层贯通 | 访问层 crate；Worker 的范围通道和 Parquet 适配；HDFS 连接表单与浏览 Driver 恢复；SIMPLE 认证和无握手的块读取 | SIMPLE 集群上浏览、Open、Preview、SQL 的结果与本地同一文件一致；取消、超时、文件被改写都按预期拒绝；第一次原生验收 | 大 |
| Kerberos 接入 | Vault 与 keytab 导入恢复；会话内票据复用；四种 AES 类型；RPC 三档保护；协商结果展示和最低保护要求 | Kerberos 集群上浏览和 Connection Check 通过，覆盖三档保护和类型 18、20；连续展开 20 个目录只取一次票 | 中 |
| DataNode 保护 | 原版 SASL 握手、AES/CTR 协商、加密密钥模式；新增依赖的决策 | DataNode 各档保护下 Open、Preview、SQL 与本地一致；第二次原生验收 | 中到大 |
| HA 与多节点 | 多 NameNode 与 Standby 切换；多 DataNode 与副本切换；主机名模式；导入 core-site.xml 和 hdfs-site.xml；纠删码和加密区的明确拒绝 | 双 NameNode、三 DataNode 的 fixture 上，切换 NameNode、停掉一个 DataNode 后读取仍成功；第三次原生验收 | 中 |
| S3 恢复 | 浏览 Driver 与连接恢复；Host 侧按范围读取；Worker 不再持有 S3 凭据 | 现有 S3 fixture 上全流程通过；Query 吞吐与此前的记录对比，差距可接受 | 中 |
| SFTP 与 FTPS | Driver 和信任界面恢复；整份副本改由访问层产生；验证连接复用是否安全，通过后才启用 | 现有容器 harness 通过；复用的验证结论记入记录 | 中 |
| 远端表格式 | 远端目录源；表插件接入 | 届时另行设计 | 大 |

规模是相对值。S3、SFTP 与 FTPS 在访问层贯通后可以与主线并行。

“访问层贯通”一段偏大。先用“本地文件充当远端”的回环后端把 Worker 一侧测通，
再接 HDFS。

### fixture

沿用 `71f2d41a1` 上的 `spikes/hdfs-app-acceptance`（Hadoop 3.5.0、Temurin 17、
MIT KDC，单 NameNode 单 DataNode），新增配置档：

- SIMPLE。这是改动最大的一档，现有 fixture 处处假定了 Kerberos。
- Kerberos 加 RPC 三档保护。NameNode 的开关已有；KDC 目前只发类型 20，要加上
  类型 18。
- DataNode 各档保护，连原版端口。现有 fixture 已有原版 DataNode 监听。
- 双 NameNode 加三 DataNode。

### 验收规则

- 证据以 fixture 上的自动化测试为主，由实现者运行。
- 原生验收只在三个关口做，由所有者来做。
- 关口之后的提交不重新触发验收，除非改到协议客户端或范围通道。

## 8. 风险

| 风险 | 后果 | 应对 |
| --- | --- | --- |
| Host 承担数据读取 | 大查询时 Host 的 CPU 和内存上升；协议解析的缺陷会影响主进程 | 独立线程池和 ADR-0299 的上限；接口可整体搬到独立进程 |
| S3 经 Host 中转变慢 | Query 吞吐下降 | 恢复 S3 时对比测量；保留 Worker 直读作退路 |
| 真实集群多样 | 发行版、旧版本、跨域信任、AD 的 KDC 可能连不上 | 只承诺 fixture 覆盖的组合；Connection Check 指出失败在哪一环 |
| 弱算法进入代码 | 3DES 和 MD5 会在安全评审中被问到 | 只用于协议要求的握手；如实展示；最低保护要求可以拒绝弱档 |
| 恢复旧代码时带回记账 | 复杂度回流 | 以 `71f2d41a1` 为源；资金参数换成简单预算；不恢复账本模块 |
| 纠删码和加密区很常见 | 一部分文件打不开 | 明确拒绝并说明原因；按遇到的频率排期 |

## 9. 按推荐接受的 11 项

所有者 2026-11-19 回复“全部按推荐”。下表每一项都是推荐值；所有者没有逐条
看过，可以更正。

写决策记录时，第 3 项比当时的推荐收紧了：SFTP、FTPS 的连接复用改为先验证
再启用。原因见第 5 节。

| # | 事项 | 推荐 | 涉及的既有规则 |
| --- | --- | --- | --- |
| 1 | 未启用 Kerberos 的集群 | 支持，并作为打通访问层的第一站 | 此前的范围只有 Kerberos |
| 2 | 访问层放在哪个进程 | 先放 Host；独立的沙箱进程留作之后的加固 | ADR-0140 选的是 Worker 直读，ADR-0242 选的是整份副本 |
| 3 | 会话内复用连接和凭据 | 当时的推荐：HDFS、SFTP、FTPS 都复用，空闲 10 分钟关闭。记录里收紧为：HDFS 复用；SFTP、FTPS 验证后再启用，且不保留密钥 | 三者此前每次操作都重新连接并认证 |
| 4 | Vault 锁定时的会话 | 清除会话里的票据和密钥；在跑的 Job 跑完 | 比 S3 的现状更严 |
| 5 | S3 的读取位置 | 恢复时也走访问层；吞吐差距不可接受时保留 Worker 直读 | ADR-0140 |
| 6 | DataNode 地址 | 跟随 NameNode 返回；地址白名单可选 | 此前要求逐个手工映射 |
| 7 | 见证比对的时机 | 每个 Job 首尾各一次 | ADR-0226 在每个范围交付之前都重新观察并比对 |
| 8 | 算法范围 | Kerberos 只支持四种 AES；握手所需的 MD5、3DES 作为新依赖引入 | ADR-0225；需要一次依赖决策 |
| 9 | NameNode 高可用与导入集群配置文件 | 纳入范围，放在“HA 与多节点”一段 | 此前的范围是单 NameNode |
| 10 | 分支与草稿 | 在 `main` 上做，从 `71f2d41a1` 恢复模块；关闭 #984、#989 | ADR-0293 |
| 11 | 验收节奏 | 三个关口做原生验收，其余靠 fixture 上的自动化测试 | 此前按提交重新签名和重测 |

## 10. 核查依据

2026-11-19 的结论来自读代码和文档，没有构建或运行任何东西。

- **分支对比。** `main`（`39d13741c`）与 `remote-storage-development`
  （`4b1d1a6a8`）的合并基点是 #986 的合并提交 `2aef72fb9`；`main` 随后的
  `0c012f9c1` 移除了远端实现和被修改的第三方 crate。
- **Kerberos provider。** `third_party/krb5/src/kdf.rs` 实现 17 到 20；
  RC4、3DES、Camellia 不存在。
- **NameNode 客户端。** `prisena-hdfs-nn/src/transport.rs` 只实现
  KERBEROS/GSSAPI；`mechanism.rs` 拒绝不含加密的 QOP 提议。
- **DataNode 客户端。** `prisena-hdfs-dn/src/transport.rs` 在 `0xDEADBEEF`
  之后交换承载 AP-REQ 的信封，之后全部是 GSS 封装的记录；它连接映射出的
  GSS 端口。
- **会话复用。** `workspace_browser/scheduler.rs` 开头写明不做连接或凭据
  池化；S3 例外，每个挂载 Root 一个 HTTP 客户端。
- **Worker 沙箱。** `main` 的 `prisena-format-worker-runtime/src/sandbox.rs`
  没有网络规则；暂停分支上，只要目录里有远端读取操作，Worker 就允许对外联网。
- **此前的相关选择。** ADR-0235 拒绝过统一的文件系统与读取接口，理由是会合并
  浏览与读取的授权；ADR-0242 把“Host 范围代理”列为 v1 不选的方案，并写了
  重访条件。ADR-0298 说明了为什么现在改选。
- **取代清单的核对。** 三条决策记录里“取代、保留”的每一条说法，都由一次独立
  评审对照旧记录原文核对过，发现的九处不完整或错误已并入记录。
