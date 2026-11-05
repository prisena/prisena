# 通用存储浏览器：完整设计与实施边界

日期：2026-10-29。状态：**本轮调研与三方模型review的整合定稿，供实施决策使用**；不是已接受ADR、现有产品能力或native验收。原研究代码基线为 `d9c769852e4cfeb85a9fc008fbd527280a70ee67`；HDFS与其他并行开发保持独立，实施前须重新核对实际合入状态。

**2026-10-29 第二轮修订**：对齐已合入 main `a499f5eb` 的 HDFS 决策——[ADR-0220](../decisions/0220-choose-checked-native-hdfs-and-bundled-kerberos.md)、[ADR-0221](../decisions/0221-own-hdfs-keytabs-and-delegate-job-tokens.md)、[ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)、[ADR-0225](../decisions/0225-require-aes256-sha2-gssapi-for-first-hdfs-cohort.md)、[ADR-0226](../decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)、[ADR-0227](../decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)、[ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md)、[ADR-0230](../decisions/0230-separate-legacy-and-gss-hdfs-datanode-listeners.md)——以及 [HDFS Connections](../HDFS_CONNECTIONS.md)、[HDFS Reader](../HDFS_READER.md)、[HDFS remote reading](../HDFS_REMOTE_READING.md) 和 [HDFS 实现计划](../HDFS_IMPLEMENTATION_PLAN.md)。浏览器核心代码（`workspace_root.rs`、`remote_discovery.rs`、Explorer 与 reducer）在 `a499f5eb` 和撰写期间前进到的 `eca77401` 上，仍与原基线相同。

到 `eca77401` 为止，HDFS 的状态如下：
- **已实现**：协议化的 Connection 设置、路径编辑和 native keytab 输入（#871、#877）；
- **已确定**：客户端与认证走纯 Rust 路线（[ADR-0232](../decisions/0232-implement-native-hdfs-with-controlled-pure-rust.md)）；
- **未完成**：Connection Check、Mounted Root Check、目录发现、识别/激活和读取的应用路径；S3 的发现命令对 HDFS 返回 `unsupportedProtocol`。依据见[第二轮复审](storage-browser-opus-hdfs-alignment-review-20261029.md)，改动清单见第 19 节，工作拆分见[并行执行计划](storage-browser-execution-plan-20261029.md)。修订内容仍是建议。

本文整合[现状与调研](storage-browser-design-20261029.md)、[分层草案](storage-browser-layered-architecture-20261029.md)、[开源抽象](storage-browser-abstractions-oss-20261029.md)、[同步证据](storage-browser-sync-oss-20261029.md)、[SFTP/SSH](storage-browser-sftp-ssh-20261029.md)、[FTP/FTPS](storage-browser-ftp-ftps-20261029.md)。外部模型的设置、输入校验值和意见裁决见[评审记录](storage-browser-review-record-20261029.md)。

## 1. 目标和准确的产品承诺

一个 Explorer 可以浏览 Local、S3、进行中的原生 HDFS，随后接入 SFTP over SSH、FTP/FTPS 等来源。目录和文件标识自动更新，断线后自动恢复；湖仓候选由统一声明规则识别，格式验证和当前表版本解析保持各自权威。

本地以事件降低变化可见延迟，远程以已验证的 change source 或预算化自动校准追赶。承诺绑定**本次活跃观察范围、实际覆盖、可用授权与有限资源**。没有原生变更日志、断点续列或足够单次扫描时间的超大目录，可能只能部分浏览；程序自动公开这一限制，不能反复从头扫描却声称最终必然到达尾部。来源例外：HDFS 的自动校准须先通过执行计划的决策门 D3（见第 5 节），在此之前 HDFS 浏览只做显式操作加手动刷新。

目录投影可随观察变化；已经打开的 Inspection Session/Query/Run 保持原 source Revision。本次“同步”不包括文件复制、上传、双向同步、远程写入或自动推进已打开的表版本。

## 2. 分层和两条执行路径

```mermaid
flowchart TB
    UI[Explorer / Workbench] --> Browser[Host StorageBrowser]
    Browser --> Projection[有界目录投影与同步状态]
    Browser --> Driver[Namespace Driver：列举与元数据探测]
    Signals[可选变化信号] --> Browser
    Driver --> Adapters[Local / S3 / HDFS / SFTP / FTP·FTPS]
    UI -->|显式 Open，opaque selection| Admission[Host Source Admission]
    Admission --> Reader[Worker：按源策略约束的 reader]
    Reader --> Format[Format Plugin / Session / Query]
    Catalog[Catalog：表身份与当前 metadata reference] --> Admission
    Policy[原 Binding / Endpoint Trust / Operation Authority / 预算] -.-> Driver
    Policy -.-> Reader
```

| Module | 拥有的复杂度 | 对外 Interface |
| --- | --- | --- |
| Explorer | 展开、选择、焦点、虚拟窗口和滚动 | 有界观察意图与生成类型的事件 |
| StorageBrowser | 观察生命周期、条目驻留、同步与公平调度、按目录提交、恢复 | observe / advance / release；独立 delivery acknowledgement |
| Namespace Driver | 原生列举/探测、能力、路径、协议错误、传输资源和清理 | 开始有限工作、取下一批、完成/失败/停止；不含远程文件 body read |
| Operation Authority | 原 Connection/Binding、用途、范围、Generation、信任与有效期 | 取得一次操作授权；每次派发和结果提交校验 |
| Source Admission / Reader | 实际源授权、source-specific Revision、有限读取与最终校验 | 已准入 reader，绝不是由目录引用直接构造任意 client |
| Format / Catalog | 格式语义；逻辑表与当前 metadata 的权威 | 格式操作和 Catalog reference；返回位置再次通过源准入 |

这些是职责分工。第一阶段在现有 `prisena-core` 中用私有 module/enum 落地即可，不要求六个 public trait、新增六个 crate 或动态存储插件系统。Driver 内可以封装 OpenDAL、object_store 或专用库；某库支持协议不等于该来源已满足应用政策。

Host 保持 engine-free；HDFS Host 无 DataNode 文件读取职责。HDFS 的读取凭证（精确的 NN/DN 服务凭证集）只交给 Host 监管的单 Job **Reader 角色**（[ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md)）；Format Worker 只收到与来源无关的 range 通道，不持有任何 HDFS 服务凭证、block token、TGT 或 keytab。现有 local magic 识别的许可不推广成远程通用探测读权限。新的远程内容读取仍走显式获准的读取路径（S3 为 Format Worker，HDFS 为 Reader 角色）。

## 3. 接入注册、配置和能力

Native registry 通过稳定 AdapterId 关联**已编入且已采用**的 namespace/source factory。Connection 配置是按协议区分的 Rust tagged union，Mount locator 保留协议原义；不把 HDFS nameservice 或 FTP path 填进 bucket/region 字段。

SSH 文件浏览首先指 SFTP subsystem。远程 shell、agent、隧道、SCP、环境 SSH config 或自动私钥来源都不是基础 SFTP 的隐式 fallback。FTP/FTPS 的控制和数据通道、HDFS NN/DN 派生端点、SSH host key 都有自己的信任/授权规则。FTPS 在 AUTH TLS 失败时能否回退明文、明文 FTP 是否只允许匿名，是 FTP 凭证/TLS 决策（执行计划 D7）的必答项；决定之前不提供任何降级路径。

能力是多轴记录：

- **枚举**：native token、连接内 handle、不可续传流、有界完整结果；原生顺序、是否支持前向 seek、是否支持特定重定位；不要由“有序”推导这些能力。
- **观察**：无事件、失效通知、可重放日志；范围、缺口和 retention 语义分别说明。
- **元数据**：实际提供的字段、来源、精度、可选原生身份及身份有效范围。未知不是零。
- **读取**：顺序、重新打开至 offset、随机范围；起点定位、终点限制、读取放大、版本约束和清理成本分别声明。
- **资格**：客户端实现、服务端协商、配置/授权允许、应用构建/cohort 验收，四者分别记录。`Unknown`、`Unsupported`、`NotQualified` 不能合并。
- **端点差异**：同一协议的不同端点能力可以不同。S3 通用桶按 UTF-8 无符号字节序列举并支持 StartAfter；S3 目录桶不按字典序、不支持 StartAfter、delimiter 只能是 `/`，CommonPrefixes 可能只属于进行中的 multipart upload（[ListObjectsV2](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html)）。v1 把目录桶标为 `NotQualified`；S3 兼容端点的顺序与一致性默认 `Unknown`，需逐端点资格化。S3 列举请求带 `encoding-type=url` 以取回精确的 key 字节，XML 无法表示的 key 或无效 XML 不得静默丢弃，须计入“无法表示的条目”。

HDFS Host的业务列举/探测面保持最小化。HDFS source kernel 只允许 getListing 与 getLocatedFileInfo 两个只读应用 RPC（[HDFS remote reading](../HDFS_REMOTE_READING.md#paths-and-endpoint-authority)）；**浏览器的列举、识别和 probe 只使用 `getListing(needLocation=false)`**，不使用 getLocatedFileInfo，不取得 block locations、DN 地址或 block token，更不缓存或转交 Worker。Activation Observation、准备观察和 Reader 的初始/逐 range/最终观察属于 HDFS 来源契约（[ADR-0226](../decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md)、[ADR-0227](../decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)），不由浏览器发起。KDC 获取、GSS 握手与清理另有 HDFS 的协议调用清单。异常块级字段必须在有界解码内拒绝，不能先无界物化。具体 RPC 和 client 方法清单由 HDFS 已有 source/cohort 检查冻结；本方案不以通用 Adapter 名义新增 RPC 或权限。

浏览能力、源读取资格和格式操作资格分别准入。类型、registry 与 capability 只负责报告已证明的事实，不能由一组布尔值自行推导新的来源保证。

Namespace 自身也必须有范围资格。Local 采用已验证的 descriptor-relative/no-follow 规则；SFTP 的 LSTAT/REALPATH 预检与 FTP 字符串路径限制不能保证中间目录未被替换。若产品要求严格不越 Mount，需服务端强制namespace约束或经验证的协议能力；未证明时不宣称与本地约束等价，必要时不开放该Mount profile。秘密和证书/host-key决策不由目录重试机制补齐。

## 4. 身份和四种游标

| 概念 | 生命周期与用途 |
| --- | --- |
| Connection Revision / Binding | 保留原配置与凭证关联；旧操作不自动切换到新 Binding |
| Mount authority epoch | 已授权 Root 身份与范围；普通文件增删不改变它 |
| Directory binding epoch | 某个具体目录绑定；已观察到子目录替换/重绑定时作废它的旧cursor和后代引用，Root本身不必变化 |
| Entry display ID | 当前保留条目的展示身份；不授权读取、不证明物理对象连续性 |
| Observation lease / view epoch | 一个 Window 的观察兴趣与投影版本 |
| Target Revision / Job Generation | 已打开来源及本次读取工作，独立于 Browser |

四种游标分别是：Host 的**ViewCursor**、驱动的**枚举 continuation/handle**、变化来源的**feed checkpoint**、前端的**delivery acknowledgement**。它们不能互换。所有请求关联 owner、lease、epoch 和 query；旧或跨 owner 引用拒绝。

### 有界展示身份算法

第一阶段仅保证条目在**驻留或固定集合的生命周期内**稳定，不承诺全目录/跨进程永久 ID：

1. Native 维护有界 `Resident`，键为 `(directory binding epoch, raw child name/key, namespace facet)`，原始字节与比较规则由 Adapter 给出。facet是稳定的命名空间角色：同名S3 object/prefix分开；普通文件系统同一个名字位置不因Unknown→File的属性补全改变key。
2. 同一键已驻留则复用 opaque display ID；首次进入驻留集合 mint 新 ID。通过完整原始键比较去重，不只比较截断 hash。
3. 选中、焦点、已展开子目录及必要祖先进入有上限的 `Pinned`，保持其导航状态。达到上限明确拒绝新增 pin 或先由用户折叠，不能静默淘汰当前焦点。
4. 非固定页可回收；以后重现可获得新 ID。前端只在已保留键范围内保持锚点，不声称对全部历史条目保持连续性。
5. 有证据的同名替换使该条目的 observation/incarnation 更新。没有观察到的 ABA 不可检测，展示身份因此不用于复用旧 source grant。

类型、可选native ID和fingerprint是后补证据；取得这些字段不自动导致伪新增。名称位置与打开的对象也要区分：`NameBinding(parent, rawName, facet)`的存在性不能由一个仍活着的旧FD/handle的`fstat`替代。选择意图区分“打开此位置当前对象”和“打开先前观察到的同一对象”；后者无法证明连续性时拒绝或要求重新选择。前者照常由native源准入重新验证和冻结Revision，不拿旧展示ID换旧grant。

这样常驻状态为 `O(resident + pinned + bounded cursors + dirty)`，没有隐含的 `O(全目录 N)` 历史 map。确定性 hash ID 可另作优化，但不是实现该目标的必要依赖，更不是授权令牌。

**比较器由来源决定**，冻结在 capability epoch 中，不共用一个全局字节序：

- HDFS 子项顺序与 `startAfter` 使用 Java **有符号**字节字典序：Hadoop `DFSUtilClient.compareBytes` 调用 `SignedBytes.lexicographicalComparator()`，见仓库 vendored 的 [DFSUtilClient.java](../../spikes/hdfs-dn-coexistence/integration/upstream/hadoop/hadoop-hdfs-project/hadoop-hdfs-client/src/main/java/org/apache/hadoop/hdfs/DFSUtilClient.java) 第 334–341 行。≥0x80 的字节（例如 UTF-8 中文首字节）排在 ASCII 之前。
- S3 通用桶为 UTF-8 **无符号**字节序；S3 目录桶无序。
- APFS readdir 按 hash 序返回，没有全局名称序。

批内顺序校验、续列进度检查和窗口合并都只能使用该来源自己的比较器。用 Rust 默认的无符号 `[u8]` 比较 HDFS 名字，会把中英文混排目录判成“乱序”或“non-progress”。main 上已合入的 HDFS 列举预检 [listing.rs](../../crates/prisena-hdfs-nn/src/listing.rs) 第 387 行目前正是用无符号 `<=` 检查批内顺序和续列 marker：只要目录里中英文名并存，整批就会被判为 Protocol 错误。这必须在目录发现接入之前改为有符号比较（见第二轮复审的补充核对，H1）。

**目录绑定的可检测范围。** 只有提供跨操作对象身份的来源，才能观察到“子目录被替换/重绑定”：Local 用 dev+ino+birthtime（不用会随子项变化的 mtime/ctime），HDFS 用目录 fileId（0 为无效）。S3 prefix 不是实体，SFTP v3 属性没有 inode，FTP `unique` 只在单个控制连接内有效；这些来源只能依据名字与类型的变化，同名替换不会改变 directory binding epoch，界面与文档须如实说明。

**选择的表示。** 有序来源的多选用“锚点 + key 区间”表示，只把焦点与少量显式选中项放进 Pinned，避免大范围 shift 选择撞上 pin 上限；无序窗口中的区间选择只覆盖仍驻留的行。

## 5. 观察、操作和协议会话分开

**ObservationLease** 是长期兴趣。**EnumerationPass** 是一次逻辑遍历。**OperationSlice** 是实际授权、预算、deadline 和资源结算的有限工作单位。一次 Pass 可以需要多个 Slice，是否能在 Slice 之间继续由协议能力决定。

OperationSlice 在开始前冻结：原 Binding/Connection Revision、精确范围和查询、目的、最大请求/条目/字节、deadline、可用 Generation 及清理额度。一个 Slice 可以执行多页/RPC，但不能因 UI 继续滚动而延长期限、续期或替换 Generation。每次新派发/重试和提交仍检查现有 gate。

HDFS 的“逐操作授权”以该明确有限操作为单位，不是每 RPC 登录。HDFS 已在[发现与额度契约](../HDFS_REMOTE_READING.md#first-policy-ceilings)中写定一次 Discovery operation 的额度：

- wall deadline 15 s，包含排队、凭证准备和重试；
- 最多 64 个 NN 批次、192 次物理 attempt、64 MiB socket 流字节，不读 DN；
- 每批最多 4096 条 status，帧 8 MiB、解码 16 MiB；
- connect 5 s，单次 NN attempt 15 s。

浏览器的 HDFS OperationSlice **直接采用这些数值**，不另立额度。每个发现操作由 Host 从原 Binding 重新获取一套 NN 服务凭证（[ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md) 第 2–3 条），至少要做一次 keytab→TGT→服务票据交换；下一次轮询或新 Slice 重新获取。一个 Slice 能否覆盖同一 Root 的多个目录，由 HDFS owner 在其 gate 中决定；未决定前按一个目录一个 Slice 计费。

**S3现状与迁移必须单列。** 原基线在打开Mounted Root时取得一次AccessLease，`S3DiscoveryClient`将签名材料与lease随Root保留，后续页和retry复用该Generation；不是每轮新取。请求前已有gate，但生产Host列举未调用已有的`admit_completion`，I/O成功后会直接插入条目。这个源码发现不是race复现，且与Worker已经存在的range/final guard无关。自动同步启用前必须补齐post-I/O、cache insertion和投影提交的completion fence。

目标设计推荐S3后台也改为有限reconciliation操作重新获取lease；这是**明确的行为变化**，需要在实施前由owner确定并更新S3/凭证文档，不由HDFS ADR自动授权。旧Root已发材料继续原语义，不能把迁移解释为Vault Lock追溯召回凭证。见[`remote_roots.rs`](../../src-tauri/src/remote_roots.rs)、[`from_access_lease`](../../crates/prisena-core/src/remote_discovery.rs)、[`AccessLease`](../../crates/prisena-core/src/connection_registry.rs)。

Vault Lock 阻止后续获取，已发凭证维持原生命周期。Expiry 阻止之后的请求/重试及需有效 Generation 的缓存使用，不追溯取消已派发请求。取消、撤销、owner release 和 deadline 各自执行其停止及晚结果规则。恢复持久化配置本身不启动 HDFS 登录；用户本次激活观察后才进入后台调度。

激活观察是否等于同意在预算内周期性发起新的 HDFS 发现操作，需要 HDFS owner 决定（执行计划决策门 D3）。HDFS 现行恢复表对 KDC/endpoint 超时写的是 “explicit retry”（见 [HDFS Connections](../HDFS_CONNECTIONS.md) 中 “Recognition, activation and recovery” 一节的恢复表）。推荐规则如下：

- 用户激活即同意发起有预算的**新**发现操作；这些是新操作，不是对失败操作的重试。
- KDC 超时按网络类错误退避。
- 认证类失败（预认证失败、密钥版本不符、主体不存在）不再自动尝试。
- NN 权限拒绝进入暂停。
- 每个 Binding 设 KDC 获取预算。

决定之前，HDFS 浏览只做显式操作加手动刷新。

Interface必须区分派发资格和完成资格，避免实现又退回一个含混的`authority.is_valid_now()`：

```text
admit_request(operation, intent) → DispatchTicket
    检查当前派发所需的范围/Generation/expiry/取消/预算，登记实际在途工作
complete_request(ticket, outcome) → ObservedResult | RefusedResult
    按ticket的冻结完成规则检查owner/operation/撤销/取消/source及deadline
    不因后来vault锁定或凭证自然到期，就默认追溯否定已派发请求
settle_operation(operation) → Settlement
    所有真实工作和协议清理结算；协议清理（CLOSE、ABOR/QUIT、连接关闭、本地凭证 owner 释放）有独立的有限额度
    HDFS 采用 service-only GSSAPI，没有服务端逐票取消（ADR-0224）
```

Ticket是内部相关性和工作账目，不进入WebView，不允许重用它派发新的请求。失败或拒绝提交也要走资源结算。

Ticket 冻结的完成规则**按来源确定**：

- HDFS：attempt deadline 在派发时截到 operation deadline 与 Generation 剩余寿命中较早的一个（[HDFS remote reading](../HDFS_REMOTE_READING.md#first-policy-ceilings)），过期后才到达的结果按该 deadline 拒收。这是冻结在 ticket 中的规则，不是“追溯否定”。
- S3：现行规则是撤销后拒收晚到结果，到期不追溯已派发的请求。
- 新来源：必须在资格记录中写明自己的完成规则。

### Registry变化到Browser Root的明确迁移

当前Connection access edit发布新Revision，但不会自动撤销旧Binding/gate；旧Session可保留原Binding直到显式撤销。当前Root事件路径也不等于已实现重绑定。目标Browser须补明确的registry→Root协调，建议规则为：

- 对本次已经激活的Root，已授权的access/Mount修改触发`Rebinding`，停止旧Browser代次的新Slice，退役旧浏览引用；按原规则清理在途操作。
  - 重建后的 Root 进入 `Rebinding(AwaitingActivation)`：保留旧投影并标注“配置已更改”，**该 Root 内的下一个浏览手势**才激活新代次。
  - 新代次经 native 授权和信任检查后才观察新配置，不能只替换 client 里的 endpoint 字符串。
  - 这与 HDFS “access 编辑后以 unchecked 状态重建 Root”的规则一致（[HDFS Connections](../HDFS_CONNECTIONS.md#configuration-and-durable-identity)），S3 也采用同一规则。
  - 是否允许仍然可见的 Root 在编辑后自动重连，由 owner 决定（执行计划决策门 D4）。
- 重新绑定的对象是Browser Root，不迁移既有Inspection Session/Run的Binding或Revision。Root更新和Session显式revoke是两种操作。
- Mount忘记/删除使对应观察退出；显式Connection撤销/删除执行已有的独立revocation规则。
- 未激活、仅从配置恢复的Root仍保持NotActivated，不因为registry事件自动登录。新信任或授权尚未满足时保留陈旧投影及解释，不要求手动刷新来完成正常恢复。

这也是待实施时明确采用的Browser行为，不声称当前代码已经存在；尤其不能把Connection编辑直接等同于原credential gate被撤销。

## 6. 大目录的两种遍历策略

### 6.1 可跨 Slice 续列的后端

只在 Adapter 明确支持时，将服务端 token/原生 seek 键保留为有界 continuation；新 Slice 重新授权后继续同一范围。每次提交都验证能力 epoch 与查询。token 不等于快照，也不能将 token 转成任意偏移或反向定位。

前向页可增量展示，回看仍驻留的页不发网络；已回收页只有在后端明确支持重定位或保留有效 checkpoint 时才重取，否则明确从新遍历定位。缓存命中不恢复旧授权。

### 6.2 不可跨连接续列的后端

FTP 目录流、基础 SFTP handle 和一般本地迭代器不能统一成无状态 token。Driver 连续、受预算地推进枚举，以有限批次交付；短暂背压有期限，不能无限等待 UI 下一次滚动而占住协议连接。背压期限按来源区分：

- FTP 数据流不能为 UI 暂停到服务端空闲超时。
- SFTP handle 不能为了滚动长期占住会话。
- Local 没有服务端超时，也没有凭证，观察期间可以持有目录流前向续读（计入 FD 预算），保证 Local 的可达范围不低于现状：Host 每目录扫描 10,000 条、可见 5,000 条。

当已交付行填满可保留窗口、达到 scan/时间/字节界限或无法继续授权时，关闭/结算当前操作，发布明确的 `Partial(reason, restartRequired)`。正常滚动不反复自动重启同一个注定达不到尾部的遍历。目录已超出这一路径的可达范围时，显示范围限制；定点检查可维护已保留条目，但不宣称还能发现所有尾部新增。

容量终止进入 `CoverageLimited(reason, policyEpoch, capabilityEpoch)`，普通timer不会清除此状态。后台只维护已声明可检查的范围，并允许另有严格低频/预算上限的重新资格化尝试；只有一次实际完成的遍历、范围缩小或经验证能力/额度变化才解除限制。网络短暂恢复不能自动解释为目录规模已可处理。该状态避免高频重复扫前缀，同时不要求服务端目录缩小后必须手动刷新才恢复。

第一阶段不引入磁盘索引。若产品随后要求无序超大目录的任意回看、全局排序或完整搜索，应增加**独立、有容量上限的索引模式**，明确源扫描是否能在一次有效操作内完成、磁盘隐私和清理。磁盘索引本身不能恢复不存在的后端 continuation，也不保证原扫描是快照。不复用 credential vault 数据库或密钥，不声称安全擦除。采用具体索引实现/策略另行决策。

### 6.3 完整大目录体验的目标模式：有配额索引

如果产品要求百万项无序目录的精确去重、任意回看和全局排序，**有界内存之外必须保留足够的外部状态，或依赖等价的服务端能力**；稳定hash和Bloom filter都不能同时提供精确seen集合与可恢复历史页。因此最终大目录模式推荐以下受配额索引，而纯内存v1明确是能力子集：

1. 每个授权Root/query的索引以原始`SlotKey`建立唯一约束，记录显示ID、观察代次、可选属性、lastSeenPass及来源。内容字节、秘密和读取grant不进入索引。
2. 单次driver扫描分批upsert；内存只留固定page cache/解析批次，磁盘索引、临时排序、事务journal/WAL与回收中的旧页均计入总配额。无全目录内存HashSet。
3. 一轮扫描提交和覆盖证据单独记录。Pass开始记录native证据cut；合法EndEvidence后，在同一目录绑定内原子发布新查询代次。对`lastSeenPass`未命中且证据不新于该cut的旧行，分页标记`NotObserved`并按本轮投影规则退出当前查询；更新于cut之后的positive不能被覆盖。未完成Pass只增加/更新已见事实，旧范围保持陈旧标识，不做缺失清理。原子发布的是索引查询代次，不是远程源快照。
4. UI用有界索引窗口和锚点回看；只有达到该索引覆盖要求时才标注全观察范围排序/搜索，partial index只对已收集范围排序。页回收不要求重新网络扫描。
5. 索引配额满或operation不能到尾时进入`PartialIndex/ProgressLimited`并停止无进展高频重启。持久化前缀不解决FTP/SFTP不存在的跨连接续列能力。
6. 索引默认由Root观察会话拥有；未来任何跨重启复用必须经过独立隐私、有效性和恢复政策。关闭后的清理是实际文件/句柄清理与best-effort残留处理，不承诺安全擦除。磁盘数据恢复也不会创建网络/源读取授权。

旧行、tombstone和旧查询代次由有额度的GC回收，不累计永久历史。pin只保留有限的失去当前证据记录，不让全目录消失项继续进入当前全局排序/搜索。索引容量包含等待GC的空间；GC赶不上写入时必须拒绝或降级新写入，不能借“稍后清理”突破配额。

这一算法选择是完整设计的目标；具体库/pin、磁盘政策与容量必须在进入实施前记录并验证。本次没有创建索引、选择新依赖或改变vault政策。

该索引模式不用于 HDFS：HDFS 可以按名字续列，回看不需要索引；HDFS 也不允许持久化发现引用与运行时状态（[HDFS Connections](../HDFS_CONNECTIONS.md#configuration-and-durable-identity)）。

### 6.4 枚举完成必须有证据

Driver返回`EnumerationEndEvidence`，说明合法协议结束、已派发结果全部处理、无解析跳过/截断、范围和目录绑定仍适用，以及实际覆盖/一致性。FTP数据EOF与控制完成回复共同决定；SFTP read-ahead允许乱序回复，收到EOF后还必须收齐并处理其前已派发的结果。枚举完成、投影提交与资源已清理是三个独立结算点。

**协议成功结束不等于无遗漏。** 已核对官方源码：Pure-FTPd在MLSD达到服务端上限后仍返回226，但回复文本说明截断；ProFTPD可跳过hidden、拒绝或facts失败条目后返回226；OpenSSH可跳过lstat失败项后返回EOF。[Pure-FTPd](https://github.com/jedisct1/pure-ftpd/blob/3097dd7841dd65952bf37c474f182e342760e2d2/src/ls.c#L1062)、[ProFTPD](https://github.com/proftpd/proftpd/blob/1aa0134dc2b69bb6ee6479ce5734591606bd9894/modules/mod_facts.c#L1744)、[OpenSSH](https://github.com/openssh/openssh-portable/blob/e4d03fbf9227cce08844c2fa9b51ffffb3985849/sftp-server.c#L1121)。

因此EndEvidence另带`CompletenessBasis`：`Qualified(profile, scope)`、`ServerReported`、`KnownTruncated`或`Unknown`；并报告client无法表示/跳过的条目。v1远程未经具体资格验证时，正常结束最多表示ServerReported，不能提升为完整底层目录。FTPS还须区分TLS合法关闭与未经认证的传输截断，按所采用TLS/服务端profile确认完成，不能只认TCP FIN。known truncation、peer隐含上限或client静默过滤都不能进入Qualified。

ServerReported可以发布“最新服务端报告的窗口”，明确其完整性未验证；窗口替换中的withdrawal不宣称物理删除。只有具体能力、服务端/端点与实测cohort证明其覆盖语义，才使用更强的覆盖推论。资格化也不把分段遍历升级为原子快照。

## 7. 增删改和覆盖：描述观察，不伪造历史

覆盖按目录/query/Pass 表示：`partial`、`truncated`、`completed traversal`，必要时携带经过验证的范围；“完成遍历”与“原子快照”是两种事实。排序本身不证明某个分页区间完整。

有限内存的核对算法：

1. Pass 开始时冻结需要核对的**当时驻留集合**，为其记录 seen 标记；本轮后来新进入驻留的条目不加入旧缺失判定。
2. 流中同原生键命中便更新 seen/事实。可见更新增量提交；事件到来不强制丢弃整轮。
3. 只有合法成功完成所需覆盖时，未见驻留项才成为 `NotObserved` 候选。失败、预算截断和部分页不产生不存在结论。
4. 对必要候选执行有预算的`NameBinding`定点probe，返回`PresentAt / AbsentInAuthorizedViewAt / Indeterminate`及观察区间。结果须绑定条目观察代次和directory binding epoch；若新列举已更新该项，迟到的“不存在”结果失效，防止旧回复删掉新ABA实例。对旧`OpenedObject`的stat不能代替名字绑定的probe。
5. `RemovedFromView` 仅表示这份最新投影不再包含该项，可源于观察、筛选或缓存回收。记录 reason，不把它转成物理删除、授权撤销或已打开 Session 的源失效。
6. 确定不存在也只是一次成功观察时的结果。FTP 550 等含混错误保留 `Unavailable/UnknownCause`；两轮缺失可用于降低视觉抖动，不能升级成永久不存在证明。

probe还要声明`ExactName / PathResolvable / OpenedObject / Ambiguous`。OpenSSH会把ENOENT、ENOTDIR、EBADF、ELOOP映射到同一个NO_SUCH_FILE，故单个状态码不证明同一父目录中该叶名字消失。[官方错误映射](https://github.com/openssh/openssh-portable/blob/e4d03fbf9227cce08844c2fa9b51ffffb3985849/sftp-server.c#L213)。

APFS保留名称大小写和normalization，而查找可能不敏感；因此旧拼写的lstat成功可能只是在解析新拼写的对象，不能永久保留旧展示名称。使用实际枚举名字或经验证的确切名称返回能力，保留原始字节和卷比较语义；属性补全与名称变更分开。[Apple APFS FAQ](https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/APFS_Guide/FAQ/FAQ.html)。不把这一行为推广到每个卷，也不在通用层硬编码一种Unicode规范化。

**HDFS 的缺失判断与特殊返回。** 浏览器不对 HDFS 做单名 probe：source kernel 的白名单里没有不带位置的单项 stat，而 getLocatedFileInfo 会带回块列表和 DN 地址。

HDFS 单批在 NameNode FS 读锁内生成，批内命名空间一致。这一性质只有经 HDFS cohort 资格化为 `Qualified(profile, scope)` 之后，才能作为该批所覆盖 key 区间内“缺失”的依据；pin 复核也相应改为重列覆盖该名字的区间，startAfter 取 HDFS 有符号序下的前驱。资格化之前，HDFS 列举按 ServerReported 处理。

getListing 的特殊返回须按下表映射，不能当成名字为空的子项或空目录：

| getListing 返回 | 映射为 |
| --- | --- |
| 路径已变成文件：一条名字为空的 status，`remainingEntries=0` | 目录被替换 |
| 路径不存在：null | 不存在 |
| 路径中有 symlink：UnresolvedPath | 拒绝 |
| 子目录 fileId 变化 | 该目录 directory binding epoch 加一 |

正向扫描批次同样可能过时：若较新的定点negative已提交，较早取得、较晚返回的list positive不能使旧项复活。每条证据保存请求观察区间和native证据代次，只有有证明的先后关系才覆盖；区间重叠/并发无法排序时保留不确定并预算化重探，不能用响应到达顺序冒充源顺序。缺失候选队列也受总量限制，不能一次创建与N相等的probe任务。

高频变化下，新的 snapshot 是分段观察所得视图。UI 可以表示“持续更新”，无须等到整棵树静止才显示首屏；也不能标成“全目录此刻一致”。

## 8. 本地监听、远程校准和三个水位

先创建并启动本地 watcher，再扫描；期间 dirty 集合有界。启动以 `FSEventStreamStart` 返回 true 为准：从当前时刻（SinceNow）开始的流不发 HistoryDone 哨兵，无法另行观测“已开始接收”。扫描结束后用 FlushSync/FlushAsync 冲刷 latency 缓冲；它不覆盖内核尚未交付或已经丢弃的事件。每轮冻结当前 dirty batch，新事件进入下一批。已完成批次可以提交，后续仍脏则继续标记校准中。持续写入不无限废弃首屏，也不通过一刀切的固定两轮重试宣称追平。

三个水位独立：

- **Source checkpoint / event receipt**：底层变化来源的位置，只适用于其协议保证。
- **Native applied observation**：Host 已经完成哪些范围/批次的核对；这是客户端观察，不是远程事务时刻。
- **Delivered/acknowledged view sequence**：某个 WebView 已收到并应用的投影次序。

没有可靠 barrier 的 watcher 不发布强 `caughtUp`。overflow、root identity 改变、event ID 失效和唤醒进入相应 reset/revalidation。源 checkpoint 的推进必须与已处理 dirty 状态一致；前端慢不能拖成无限事件队列。第一阶段不持久化跨进程 feed checkpoint，重启重建基线。

远程无 feed 时轮转扫描兴趣范围，利用已返回 metadata，避免 N+1 stat。恢复前台/网络/授权可提高优先级，但系统网络“可达”只是唤醒信号，不证明目标服务、权限或信任已经恢复。

## 9. IPC 交付与慢前端

建议外部命令仍为 `observe(existing?, intent)`、`advance(lease, viewCursor)`、`release(lease)`。另有传输级 `ack(lease, epoch, sequence)` 和受控 reset 请求；不为保持方法数量而把 ack 隐藏在不明确的语义里。lease 的重复创建/更新用 request ID 保证幂等。

`advance`的定位意图可为`Next(viewCursor)`或`AtAnchor(viewEpoch, projectionAnchor)`。anchor只引用本lease的窗口/索引，不是任意路径；不可回看的纯窗口模式明确拒绝已回收anchor并返回重定位方式。索引模式与窗口模式在阶段A就冻结相同的定位/能力协议，后续新增索引不会重新解释旧cursor为远程token。

owner从native调用方取得，不能信任WebView传入Window ID。每个owner文档代次的控制命令按单调request sequence提交；native在短临界区接受命令后立即回执，后续I/O异步执行。保留有限回执窗口及常数空间high-water mark：相同sequence/相同请求在窗口内重放既有结果；不同payload拒绝；已淘汰的旧sequence返回`RetryWindowExpired`，绝不重新创建lease。乱序新命令请求对齐，文档重载更换owner代次；必要时通过有界当前lease投影恢复，不能为幂等保存无限历史。

第一阶段明确选择**文档重载即退役旧代次全部Browser lease**：native在文档替换时阻断旧命令/晚投影，释放其兴趣并让原操作按既定取消/清理规则退出；旧引用返回`OwnerEpochGone`。新文档在当前Window合法Root范围内重新observe，不能透明继承旧Browser lease。凭证按已接受的[ADR-0235第7条](../decisions/0235-freeze-storage-browser-observation-contract.md)与[ADR-0239第4条](../decisions/0239-complete-storage-browser-native-integration-seams.md)的原Root有限操作政策处理：S3的`MountedRootGeneration`由native Window Root继续持有原已发行AccessLease，前台浏览和重载可交接该挂载代次；这不是从旧WebView继承秘密，也不把Browser lease退役当作凭证撤销。WP9后台校准的`FreshPerOperation`仍须重新获取，vault锁定时暂停且不弹解锁窗口。HDFS及其他来源保留各自的每操作获取、Binding与角色门。前述lease投影恢复只用于同一仍活着的文档代次的传输重连，不跨文档代次。旧清理任务仍由独立资源owner计费，不因新文档出现就丢弃。这个Browser规则不改变独立Session/Run既有恢复与保留契约。文档重载不是配置恢复：本进程中已激活的Root可以重新observe（对HDFS而言，这仍属于用户已开始的浏览）；只从配置恢复的Root仍为NotActivated。

事件为有界 `Snapshot`、`Patch`、`Status`、`ResetRequired`，每个带 lease/epoch/sequence，Patch 声明精确 base。前端只应用同 epoch、base 匹配的更新；重复确认幂等，缺口请求重新投影。

ack只能确认该lease/epoch实际已发送的序号，不能越过last-sent或确认未完成snapshot事务。旧epoch确认不改变新epoch的缓存/资源；重置控制消息预留独立有限空间，不能被数据队列堵死。

每 lease 保留有限在途窗口，慢消费者的更新合并为“最后已确认视图到最新目标视图”的有界差异；不能随意把不同 base 的 patch 拼接。无法在预算内保留差异则发送 ResetRequired，下一份 snapshot 原子替换当前窗口。大 snapshot 分段时有 begin/end、总界限与中止语义，未完整收到前保持旧视图带陈旧标识。

ResetRequired锁存一次并等待恢复握手，不持续排队新的reset。Status同样绑定适用epoch/sequence，旧状态不能覆盖新视图。UI投影reset只重发有界窗口，不自动作废仍合法的EnumerationPass；取消底层扫描另有明确原因。ACK表示reducer验证并应用完成，不能只表示消息到达桥接层。

只有当前有界窗口进入 WebView；回收也是投影事件，不能让 native 已释放而前端无限保留历史行。不会复用 Worker Job 的结果轮询来传 Browser 更新。

## 10. 取消、清理和无法及时停止的工作

Driver 独占协议状态；取消控制柄独立可克隆，不要求在 `next(&mut self).await` 外同时借用同一个对象。排队取消、停止新派发、禁止晚提交是立即可执行的本地动作；真实清理仍有自己的状态。

```text
Queued → Authorizing → Running → Completing → Settled
   └──────── cancel/revoke ─────→ Stopping → Draining → Settled
                                               └──→ Quarantined
```

`drain deadline` 到达后可退役所拥有的连接/channel，但**关 socket 不等于任务退出、值 Drop 或账目归零**。尚存工作进入有界 Quarantined 账目，继续占用真实 permit/内存计费；不能先释放槽再无限发替代请求。达到隔离上限时，暂停**该 Connection/endpoint** 的新工作并报告原因，待实际 join/释放后恢复。进程级隔离总量只作最后兜底：一台服务端出问题，不应暂停同类 Adapter 的其他连接。第一阶段不通过杀死整个 Host 来伪造清理成功。

访问派发与清理派发分开。CLOSE、ABOR/QUIT、读完最终控制回复、channel/连接关闭以及本地凭证 owner 释放，只获得关闭原操作已拥有资源所需的有限权能，不重新取凭证、不读取用户数据、不扩大endpoint；访问授权被撤销不应挡住这种清理，也不能借清理豁免执行新的读操作。SFTP响应按request ID和handle incarnation归属，不能因服务端复用handle槽位而串到新目录；协议状态不明的FTP控制连接不复用。

FTP 必须消费或隔离控制/数据通道剩余回复；SFTP 的 in-flight request/handle/channel 必须明确归属。HDFS 采用 service-only GSSAPI（[ADR-0224](../decisions/0224-use-service-only-gssapi-for-controlled-hdfs.md)），**没有服务端逐票取消**：清理就是在本地停止并 join 实际工作后，释放凭证、上下文和缓冲的 owner，不重新解锁 vault、不取 keytab。已签发的服务凭证在签发方到期前仍可能有效，这一点必须如实披露，不宣称远端残留权限已经消失。

## 11. 调度、缓存和明确的资源界限

第一阶段选择**Window/Root 独立投影与操作，进程共享纯预算 scheduler**。不做跨 owner 网络合并和认证连接池。以后若开放某种共享，须独立证明其授权与取消语义；HDFS 的既定约束保持不变。

**HDFS 预算是聚合控制器的子账户。** HDFS 已规定一个全应用聚合（[HDFS Reader](../HDFS_READER.md#private-transport-and-first-ceilings)）：Reader、Host 准备/发现与 Format Worker 的 HDFS 别名合计 4 条 NN 通道、8 个 DN attempt、32 个排队操作、64 个任务、256 MiB live ownership，其中 Host 发现保留数据 32 MiB；排队时间计入原操作的 deadline。

浏览器不另立 HDFS 额度：

- 后台校准最多占 1 条 NN 通道，并且永远不占最后一条；
- 前台的 Activation/准备观察和 Reader 优先；
- 先在浏览器层拿到通道预留，再创建 Slice，避免 15 s deadline 耗在排队中。

调度至少区分前台直接操作、可见目录、展开目录、后台校准/识别；公平保底避免长期饥饿，前台读取保留预算。每 Connection/Root/Pass 有并发和速率限制，禁止每目录独立无协调 timer。认证、请求、retry、read-ahead、取消后到达字节、解析分配及清理都计入实际账目。

分别统计UI window demand、driver batch与实际网络请求：一个native批次可以拆成多个UI窗口，也可能为一个UI页产生多个协议请求。现有S3路径把最大500传给实际List请求是该实现事实，不能推广为未来所有Adapter都具有同样倍数关系。

预算包括隐藏副本：Pass起始resident基线与seen标记、native当前目标与前端已确认基线、在途patch/序列化buffer、snapshot未提交双缓冲、pin引用及原生路径容量。共享引用可以避免重复payload但不能漏算容器/保留期限；Window/Root各自上限之外还必须有进程总上限。构造新的snapshot或重置所需空间要先预留，失败时保留旧投影并报告容量状态。

实施前必须在一个版本化 `BrowserPolicy` 中冻结下面这些参数；当前已实现数字与新建议不能混用成验收：

| 轴 | 第一阶段规则 |
| --- | --- |
| 页条目数 | 原基线Host省略limit时为100；实际UI经`evidenceWindowRows()`缺省传50，最大500。目标把UI窗口和native batch独立配置，并另加编码字节上限 |
| 驻留/固定/目录数 | 同时有条目与实际容量字节上限；既有20,000 Root条目只是现状基线，不代替新内存证明 |
| 原始名/locator/单条metadata | 各协议原生上限与产品接受上限取更严值；超限明确拒绝，不截断后访问 |
| 协议输入 | body/packet/line/集合长度在增长前受限；不能先collect再验大小 |
| 工作片 | 固定请求/页/条目/字节/deadline和保留cleanup额度；不得从UI续期 |
| IPC | 事件字节/行数、在途数、待确认保留、reset控制消息空间都有限 |
| 事件/识别 | 有界dirty、probe队列、负缓存；超限合并scope invalidation |
| 资源/隔离 | FD/socket/task/operation permit独立上限；Quarantined未释放资源仍占账 |

具体数字由两个有限原型测出并随实现提交；本设计不把模型提出的2MiB、10秒或1.5秒当作事实或跨协议SLA。新Adapter若无法提供这些边界，则不进入可调用cohort。

## 12. 格式识别和当前表版本

候选规则继续来自已准入 format declaration；不在 Browser 另建格式清单。已列出的名称/类型优先，展开或选中目标的必要 marker probe 次之；扫描到百万子目录不意味着对每个目录遍历其 markers。

缓存记录规则版本及具体依赖观察，任何关键依赖失效就重新检查。权限失败、超时、预算耗尽和未知协议错误不写成“不支持”；多个命中保留歧义。候选与 build 当前可用操作分别呈现。

HDFS 第一 cohort 只有声明中的 `.parquet`/`.pq` 扩展名提示，以及通用的显式 Open As（[ADR-0227](../decisions/0227-configure-explicit-hdfs-connections-and-file-activation.md)）。目录不会成为表候选（Delta/Iceberg 声明只支持 localDirectory），Host 也不读 DN 字节。因此 v1 不在 HDFS 上调度 marker probe。

真正 Open 才验证格式/协议版本和 source policy。Iceberg 当前 metadata 或特定 Delta catalog-managed 提交需要相应 Catalog/表权威；浏览目录中最大文件名不是通用当前版本。Catalog reference 进入 Source Admission 重新检查端点/Connection/范围，不自动获得全部存储权限。

## 13. Source guarantee 的准确组合

使用 source-specific qualification profile，描述对象定位、读取期间检查、条件请求/明确版本、最终校验、成员闭包及已知限制。它们不是一个可全序比较的 `weak/strong/immutable` 枚举。

格式操作声明所需的读取形状和已采用的来源资格；Host/Worker 在真实接入矩阵中匹配，不能仅凭UI或provider自报capability放行。每次range、重试和final fence由实际reader/Job所有者执行；保留leaf的简单 `len/read_range` seam。

- **Local 现有路径**：已打开FD与device/inode/size/mtime witness；逐次读取前后检查与最终检查。防止随路径替换切换对象，但不是任意恶意原地覆写下的内容快照。
- **S3 现有路径**：每次range使用If-Match/可用VersionId，核对返回witness/长度/range并最终验证；依赖具体服务端条件语义，ETag不是通用内容hash。
- **HDFS**：[ADR-0226](../decisions/0226-validate-closed-hdfs-file-witnesses-before-publication.md) 选定 **observed-witness validation**，由单 Job Reader 角色执行（[ADR-0228](../decisions/0228-isolate-hdfs-credentials-in-a-job-reader-role.md)）。
  - 冻结 File ID、可见长度、mtime 和有序内容向量（block-pool、块 ID、GS、偏移、长度）。
  - 每个成功 range 在交付前，都要做一次新的完整 NN 观察并与原 witness 比对。
  - 进入终态前要执行预留的最终 NN fence；在最终成功之前，range 都只算 provisional。
  - 它保证观察到的不一致不会产生成功结果；它**不是**原子读、snapshot、读租约或内容摘要，也不保证能发现每一次中间修改。
  - 第一 cohort 只支持已关闭的普通 replicated 文件，`.snapshot` 路径被拒绝。
- **FTP/SFTP**：目录可用和offset可用并不自动授予现有live读取资格；具体profile采用前保持相应操作不可调用。任何显式捕获副本模式另行定义，只能证明捕获产物，不反证传输时原来源未变。

## 14. 错误恢复与用户体验

| 情况 | 处理 |
| --- | --- |
| 暂时网络/服务错误、限流 | 有界退避+jitter，保留已观察内容；前台/唤醒/网络信号提高优先级 |
| continuation失效、feed缺口 | 作废对应Pass，按能力重建；不可续传则明确重新扫描/范围限制 |
| 新凭证获取被锁定 | 暂停需要新获取的Slice；已发材料保持既定语义，解锁事件恢复，不循环弹窗 |
| 信任变化/证书拒绝 | 阻止不可信的新连接，需明确的信任修复；不由自动同步静默接受 |
| 权限拒绝或原因不确定 | 保留陈旧状态，抑制高频重试；允许低频预算化复查/重新激活触发，避免服务端权限恢复后永久卡死 |
| 预算/容量不足 | 标注具体覆盖与继续能力；不报空目录，不宣称已同步全部范围 |
| 无法及时drain | 隔离未完成工作并保持计费，达到上限暂停该Connection/endpoint的新工作 |
| HDFS KDC/NN失败 | KDC不可达或超时按网络类退避；预认证失败、密钥版本不符、主体不存在进入认证暂停，不自动再试，避免重复失败触发KDC/AD账户锁定（推断，待核验）；NN AccessControlException按权限拒绝处理；是否允许自动发起新的发现操作见决策门D3 |

Host→UI 边界目前把 CredentialUnavailable/Unauthorized/Revoked/Expired 合并为 PermissionDenied，把 EndpointUnavailable/Throttled/OperationExpired 合并为 WorkerFailure（[workspace_root.rs](../../crates/prisena-core/src/workspace_root.rs) 第 822–838 行）。上表的自动恢复离不开这些区分，第 1 步必须把分类一直贯通到 wire。

常态UI只显示必要事实：已显示多少、是否还有可取得内容、最近校准范围/时间、正在追赶或暂停原因。协议水位、token、task账目属于诊断，不进入普通浏览操作流程。刷新保留为诊断动作；正常变化与可恢复暂时错误不依赖用户刷新。

## 15. 实施顺序与证据

1. **固定契约**：用真实native分页ID模式修复re-list/merge矛盾，定义resident/pinned、operation slice、delivery base/ack和取消owner；提前冻结纯窗口/索引两种容量profile及anchor语义，索引可以后续实现但不是最后才决定其接口。先不切新库。
2. **Local/S3接入**：锁外I/O；bounded streaming输入；Local descriptor-relative目录访问；有限投影、自动校准和IPC reset。保留既有Session/Query语义。
3. **HDFS并行对齐**：Host Namespace与Worker Source分别接入；其认证、算法、源政策、构建与native gates不被Browser替代，也不等待FTP/SFTP完成。
   - 第 1 步须先于 [HDFS 实现计划](../HDFS_IMPLEMENTATION_PLAN.md#staged-implementation)的 Stage E（Connection 与 Root discovery）合入，或者与之放进同一个 PR 序列，避免 HDFS 发现落到现有“持锁 I/O、首页即删子树”的 RootSource 上。
   - HDFS 发现 Driver 随 Stage E 在 HDFS 已有的检查 cohort 中验证。
4. **SFTP/FTP浏览资格**：真实协议桩验证stream/handle、trust、末尾回复、取消和资源边界；先交付可证的浏览范围，live读取profile单独采用。
5. **更大无序目录/Catalog**：若需求要求完整索引或逻辑表发现，分别进入有界索引模式与Catalog接入；不以本次设计直接批准新依赖/凭证/持久化政策。

两个优先原型：

- **确定性观察模拟器**：有序token、无序handle、不可续传流；1k/100k/1M输入；所有await点注入增删改、ABA、overflow、过期、慢WebView和旧回复。验证保留内存与输入N解耦、无旧epoch提交、覆盖真实、有限重启、资源不提前归零。
- **本地 watcher 与目录句柄原型**（第二轮修订后的第二优先，第 2 步的阻断项）：在真实 APFS 上（大小写敏感、不敏感的卷各一个）验证以下几点，并记录首屏、事件可见延迟、峰值内存和 FD。
  - RootHandle 逐级 openat；
  - validate 与 opendir 之间的替换；
  - 大小写改名与 NFC/NFD 改名；
  - RootChanged；
  - Flush 时序；
  - 网络卷降级。

**真实协议生命周期原型**移到第 4 步开始之前。FTP 与 SFTP 优先揭露隐藏的全量分配、空闲超时、取消与末尾回复；HDFS 在其已有检查 cohort 中随 Stage E 验证 Slice 授权、有符号序续列和清理。记录实际请求、认证、字节、首屏、全轮时长、峰值内存、FD/socket/task 和 cleanup。

各步骤如何拆成可并行的工作包、决策门和 Agent 规程，见[并行执行计划](storage-browser-execution-plan-20261029.md)。

设计单元证明、协议库/fixture证明、应用native验收和性能测量分别记录。Browser Mock只能验证展示；文档、模型review或fixture成功不改变产品支持状态。

## 16. 设计不变量到验证用例的映射

以下是实施验收要求，**本次未执行，也没有通过结论**。数值容量以版本化BrowserPolicy为准；测试不能绕过实际decoder/client来伪证生产边界。

| ID | 场景 | 必须观察到的结果 |
| --- | --- | --- |
| B01 | 100k/1M有序及无序输入、远距离重复、连续前后翻页 | 纯窗口状态不随历史N无限增长；索引模式精确去重且磁盘/缓存均在配额内；回看能力与profile一致 |
| B02 | Unknown→File、缺ID→补ID、同名object/prefix | 前两项不制造伪新增；facet不同项不合并；真实替换更新观察证据 |
| B03 | Root不变但子目录delete/recreate；中间symlink替换 | 旧DirectoryBinding的cursor和后代引用失效；不按旧显示路径静默重绑定 |
| B04 | 首段缺失、遍历中断、预算截断、拒绝访问 | 不推断源删除/NotTarget，不报告完整覆盖；旧视图带真实状态 |
| B05 | ABA在probe发起/返回/提交之间发生，新positive先提交 | 带旧证据版本的negative不能撤下新观察；旧FD存在不证明名字仍绑定它 |
| B06 | SFTP EOF早于之前的READDIR回复；FTP EOF后426/451 | 不产生假完成；协议结果收齐/处理且终止合法才生成EndEvidence |
| B07 | 每次不可续传扫描固定在同一位置到期 | 进入ProgressLimited并限制重启总成本；不声称最终必到尾部 |
| B08 | watcher事件持续洪水、overflow、wake、ID失效 | 首屏持续推进，dirty有限且gap显式；不等世界安静才提交、不伪报caught-up |
| B09 | WebView暂停消费、旧Status交错、ACK超last-sent | 保留量有限；拒绝非法ACK；reset锁存且有控制通道空间；UI重置不无故重启合法scan |
| B10 | observe/advance重复、不同payload复用seq、回执已淘汰 | 无重复lease/双重cursor消费；旧请求明确过期，不保留无限幂等历史 |
| B11 | 锁vault、Generation自然到期、Connection撤销分别注入 | 锁仅阻新获取；expiry阻新派发但在途遵原完成规则；撤销按独立fence拒绝晚提交 |
| B12 | 慢网络cancel、阻塞任务不退、cleanup许可耗尽 | 预留清理可推进；未退出工作持续计费；Quarantined达到上限后拒绝新工作，不提前account-zero |
| B13 | 同owner两个lease关闭一个；不同Window同路径 | 只释放指定兴趣；无跨owner引用/凭证泄露；根关闭不关闭独立Session/Run |
| B14 | host key变化、证书失败、FTP PASV异常地址、HDFS派生端点 | 不静默接受新信任/扩权；失败不会变成空目录或普通无限retry |
| B15 | KDC临时失败、权限恢复但无通知、网络变化通知缺失 | 按明确恢复计划推进；无通知也可预算化重试；禁止探测时诚实说明无法自动知道恢复 |
| B16 | 大名字/非法编码/超长packet、实际批次大于UI窗口 | 分配前拒绝或有界处理；原始名字不碰撞、不截断后访问；请求统计反映实际网络工作 |
| B17 | 索引/WAL/临时排序配额满、进程异常退出 | 有界失败与partial状态；恢复不把磁盘记录变成源授权；无安全擦除假声明 |
| B18 | Footer后源变动、range返回不同witness、final fence失败 | 各source profile按真实保证拒绝或标注；现有Local/S3检查不被通用reader包装丢弃 |
| B19 | 百万子目录及marker频繁变化、多个格式命中 | 探测按兴趣/预算执行，不N+1全树放大；歧义和未知保留，不自动开放表读取 |
| B20 | native多窗口、light/dark、最小窗口、重连中键盘操作 | 展开/焦点/滚动在声明稳定范围内保持；失效范围有说明；没有无限append的JS状态 |
| B21 | FTP226+截断提示、静默facts失败、SFTP跳项后EOF | 成功终止仍不伪报Qualified；最新服务端报告与无遗漏覆盖明确分开 |
| B22 | 大小写/normalization改名、NO_SUCH_FILE实际来自父路径错误 | 不因旧拼写可解析而保留幽灵项，不将含混状态码直接删叶节点 |
| B23 | 慢S3期间同步关闭Root、同时操作其他Window | 固定锁序，不在进程windows锁内等待Root I/O；所有界面命令保持可响应 |
| B24 | S3列举已派发后显式revoke；Connection edit与revoke分开测试 | 缺少completion gate的路径被补齐；晚结果不发布；编辑后的Browser重绑定与旧Session原Binding独立 |
| B25 | HDFS中英文混排目录，批内与批边界都跨越有符号/无符号序差异 | 完整列出，不判乱序或non-progress |
| B26 | HDFS子目录fileId变化、路径变为文件、路径不存在、路径含symlink | 分别映射为绑定变化/目录被替换/不存在/拒绝；不出现名字为空的子项 |
| B27 | 4条NN通道被Reader与多个窗口的发现争用 | 前台Activation/Open有保留通道；Slice不在排队中耗尽deadline |
| B28 | 自动校准中注入KDC超时、预认证失败、NN权限拒绝 | 只有超时退避重试；认证失败不再自动尝试；KDC请求次数有上界 |
| B29 | 已激活的HDFS/S3 Root被编辑access | 没有用户手势时不发生任何KDC/NN/HTTP访问；旧投影标注“配置已更改” |
| B30 | HDFS发现进行中Generation到期 | 不再派发新批次；晚到批次按ticket规则拒收；投影为Partial |
| B31 | Local超大目录持续前向浏览 | 可达范围不低于现状（每目录5,000可见/10,000扫描）；持有的目录流计入FD预算 |

实现提交还需按仓库矩阵运行Rust/前端/生成wire/Host依赖检查，更新owning docs并记录真实native源码与构建cohort。独立HDFS/格式接入的检查继续执行，Browser验收不替代它们。

## 17. 对应现有代码的落点

这些是建议改造位置，本次没有创建或修改下列生产模块。

| 现有入口 | 改造责任 |
| --- | --- |
| [`workspace_root.rs`](../../crates/prisena-core/src/workspace_root.rs) | 将持锁I/O和一次性重建条目拆成Browser状态提交与有限Driver工作；保留授权Root/Entry入口，迁移完后删除重复状态路径 |
| [`remote_discovery.rs`](../../crates/prisena-core/src/remote_discovery.rs) | 封装现有S3 Driver；前移输入界限、保留自然metadata、提供真实batch/终止/成本；不顺手改成任意协议client |
| [`connection_registry.rs`](../../crates/prisena-core/src/connection_registry.rs)、[`source_authority.rs`](../../crates/prisena-core/src/source_authority.rs) | 原Binding、每操作授权和读取grant的seam；浏览操作ctx与Worker delegated source分别演进 |
| [`workspaceRootReducer.ts`](../../src/workbench/workspaceRootReducer.ts) | 纯投影：应用snapshot/patch/window回收，校验epoch/base；不重建native placement/权限规则 |
| [`nativeInspectorApi.ts`](../../src/api/nativeInspectorApi.ts)、[`useWorkspaceSources.ts`](../../src/workbench/useWorkspaceSources.ts) | 生成类型的观察命令/事件、应用后ACK、lease释放；统一调度并消除重复识别循环，不在前端引入每目录timer |
| [`WorkspaceExplorer.tsx`](../../src/components/explorer/WorkspaceExplorer.tsx) | 保留虚拟化/焦点；发兴趣与定位意图，显示范围和恢复状态；不处理协议token |
| [`host.rs`](../../src-tauri/src/host.rs) | 从真实调用Window/文档代次绑定owner，小型Tauri facade；不放大权限、不接受任意renderer路径 |
| [`Parquet reader`](../../plugins/formats/parquet/native/src/source.rs)、[`SDK`](../../crates/prisena-plugin-sdk/src/adapter.rs) | 保留现有source-specific逐次/最终guard和Job所有权；新增来源通过独立Reader backing及其gates |
| [HDFS 实现计划](../HDFS_IMPLEMENTATION_PLAN.md) Stage E、已合入的 [`prisena-hdfs-nn` 列举](../../crates/prisena-hdfs-nn/src/listing.rs)（批次预检、500 条公开页、一次性 ServerCursor） | HDFS Namespace Driver 在现有 NN 列举之上实现浏览器的 Driver 接口：`getListing(needLocation=false)`、有符号序续列（先修正第 387 行的无符号比较）、批次拆页、按 HDFS 发现额度划分 Slice、聚合控制器子账户。由 HDFS 轨道拥有并过其 gates；浏览器只提供接口与一致性测试 |

若文件体量需要拆分，建议先在core内建立私有`workspace_browser`目录，集中projection、operation、reconciliation、delivery与driver实现；只有真正的依赖隔离/复用理由才提取新crate。跨WebView和private IPC字段继续由Rust定义，执行既有wire生成链，不手写TypeScript镜像。HDFS并行工作可以先对齐这些接口，不能为迁移修改既定source pin或跳过其采用检查。

## 18. 本轮评审后的取舍

三位reviewer均认可保留Host观察/Worker读取双路径。主评审没有按投票接受所有建议：代码/协议事实独立核对，架构方案按具体不变量与可实现性裁决。

| 取舍 | 本文选择 |
| --- | --- |
| 确定性全局ID还是有限身份 | v1只承诺resident/pin生命周期稳定；完整索引模式在其代次内稳定。不为展示ID强加新hash依赖，也不让它承担授权 |
| 硬截断、每次O(N)选择扫描还是索引 | 纯窗口是明确能力子集；完整百万无序体验以quota index为目标，接口提前冻结。无续列时索引也不保证尾部可达 |
| 每页新授权还是永久会话 | 有限OperationSlice，可含多请求；不能续期为永久观察。HDFS粒度与S3从Root级lease的迁移分别确定 |
| EOF/226是否意味着完整 | 否；传输结束、ServerReported与Qualified覆盖分开，client/peer跳项和截断必须保真 |
| 全序strong/weak Revision | 不采用；使用来源专属多轴profile，保留现有Local/S3真实guard，HDFS/FTP/SFTP独立准入 |
| 通用六层框架和远程事件平台 | 不采用；先用私有module/enum、一个协调器及本地提示。未来有真实需求和合格来源时再扩展feed/Catalog实现 |

实施前仍需明确并验证的事项不是模型review能替代的：S3 discovery授权生命周期行为变更、HDFS扫描片额度与现有source/cohort决策、索引磁盘/隐私/依赖政策、FTP/SFTP认证与信任profile、实际BrowserPolicy数值和各Adapter结束/覆盖/清理资格。本次没有新增生产依赖、远程设施或凭证来源。

本轮完成的是完整设计、事实核对与评审裁决。24项验收场景仍是待实施执行的要求；没有以模型意见代替benchmark、协议fixture或native应用结果。原送审五文件保留原样，校验值和各模型最终答复摘要见[评审记录](storage-browser-review-record-20261029.md)。

## 19. 第二轮修订记录（2026-10-29）

本节依据[第二轮复审](storage-browser-opus-hdfs-alignment-review-20261029.md)、main `a499f5eb` 上的 HDFS 决策，以及撰写期间 main 前进到 `eca77401` 之后的补充核对。下列修订仍是建议，没有实施，也没有 native 验收。HDFS 契约文档本身没有修改：对它们的相应改动列为执行计划中的工作包 WP-H0，需要 HDFS owner 接受。

| 修订 | 位置 | 依据 |
| --- | --- | --- |
| HDFS 凭证只交给 Reader 角色；Format Worker 不持有 HDFS 凭证 | 第 2 节 | ADR-0228 |
| 浏览只用 `getListing(needLocation=false)`，不用 getLocatedFileInfo | 第 3 节 | HDFS remote reading 的 RPC 白名单；复审 H8 |
| S3 目录桶、兼容端点、`encoding-type=url` | 第 3 节 | ListObjectsV2；复审 N6 |
| FTPS 是否允许降级列为 D7 必答项 | 第 3 节 | 复审 N6 |
| 比较器由来源决定（HDFS 为有符号字节序） | 第 4 节 | vendored DFSUtilClient.java；复审 H1 |
| directory binding epoch 的可检测范围；区间选择 | 第 4 节 | 复审 N4、N5 |
| HDFS Slice 直接采用发现操作额度；每个操作获取 NN 服务凭证 | 第 5 节 | HDFS remote reading、ADR-0224；复审 H2 |
| 自动发现操作列为决策门 D3 | 第 1、5、14 节 | HDFS Connections 恢复表；复审 H4 |
| ticket 冻结来源专属的完成规则 | 第 5 节 | HDFS remote reading；复审 H10 |
| Rebinding 进入 AwaitingActivation；决策门 D4 | 第 5 节 | HDFS Connections；复审 H5 |
| Local 背压期限与可达范围不退化 | 第 6.2 节 | 复审 N1 |
| 磁盘索引不用于 HDFS | 第 6.3 节 | HDFS Connections；复审 H10 |
| HDFS 缺失判断需先资格化；特殊返回的映射 | 第 7 节 | 复审 H8、H9 |
| FSEvents 启动与 Flush 的措辞 | 第 8 节 | 复审 N3 |
| 文档重载与 NotActivated 的关系 | 第 9 节 | ADR-0227 |
| 删除 HDFS token cancel；隔离按 Connection/endpoint 暂停 | 第 10 节 | ADR-0224；复审 H6、N2 |
| HDFS 预算是聚合控制器的子账户 | 第 11 节 | ADR-0228、HDFS Reader；复审 H3 |
| HDFS 识别不做 marker probe | 第 12 节 | ADR-0227；复审 H10 |
| HDFS 采用 observed-witness validation | 第 13 节 | ADR-0226；复审 H7 |
| HDFS 失败分类；错误分类贯通到 wire | 第 14 节 | 复审 H4、N6 |
| 第 1 步先于 HDFS Stage E；第二个原型改为本地 | 第 15 节 | 复审 H2 |
| 新增验收 B25–B31 | 第 16 节 | 第二轮复审 |
| 补充核对 main `eca77401`：HDFS 设置与 keytab 已实现；H1 确认为已合入代码中的缺陷（`prisena-hdfs-nn` listing.rs:387） | 状态行、第 4 节、第 17 节 | 第二轮复审补充核对 |
| HDFS Driver 的落点 | 第 17 节 | HDFS 实现计划 |

验收场景由 24 项增至 31 项，仍是待实施执行的要求。仍需 owner 决定的事项汇总为[并行执行计划](storage-browser-execution-plan-20261029.md)第 2 节的决策门 D1–D11。
