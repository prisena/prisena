# 通用存储浏览器：分层、权限与 Adapter 接入设计

日期：2026-10-29。基于 `d9c769852e4cfeb85a9fc008fbd527280a70ee67` 及当前工作区的 HDFS 决策和调研。**本文是架构建议，不是已接受 ADR、应用实现、依赖采用决定或 native 验收。** 不改变正在进行的 HDFS 路线、源读取政策、凭证政策和任何 source pin。

本文补充[原调研](storage-browser-design-20261029.md)，把 Local、S3、正在推进的 HDFS，以及未来 FTP/FTPS、SSH/SFTP 放入同一设计。这里的同步仍指浏览视图自动跟随外部变化，不包含上传、下载镜像、双向文件同步或远程修改。

## 1. 建议：统一浏览观察，分离命名空间、字节与认证

建议由 Prisena 拥有一个有深度的 `StorageBrowser` Module：调用者只表达“观察哪个目录、需要更多内容、何时释放”；分页、缓存、更新、恢复、预算和取消集中在它的 Implementation。真正变化的 Seam 是底层命名空间访问及可选变化来源；不同 Adapter 提供真实能力，不能把一切伪装成 POSIX 文件系统。

同时保留独立的已授权 source access 路径。**能列目录不代表能读文件，能按 offset 读取不代表能绑定可靠 Revision，支持某协议也不代表它已经通过 Prisena 的应用接入和验收。** 后两点尤其影响 HDFS、FTP 和 SFTP：增加一个库支持的 scheme，不应自动激活 Parquet Preview、Query 或湖仓表读取。

当前代码已经给出了两个真实 Adapter 的差异：Local 持有 `ReadDir`，S3 持有 continuation token；两者如今直接放在 `RootSource` 中，list/recognize 在 Root 锁内执行，并在 fresh listing 时删除旧子树、重建 ID。[当前 Root 实现](../../crates/prisena-core/src/workspace_root.rs) 因此最先需要改变的是目录观察的状态与提交模型，而不是先找一个覆盖最多协议的 SDK。

### 方案比较

| 方案 | 主要收益 | 主要代价 | 判断 |
| --- | --- | --- | --- |
| 在现有 Local/S3 分支继续加入 HDFS/FTP/SFTP | 改动直接，近期接入少 | 分页、刷新、错误、缓存和认证分支逐渐进入 Root、UI 和 source code；容易把 S3 的 ETag/HTTP 假设带入其他协议 | 只宜作受控过渡 |
| 用一个万能 `Filesystem` Interface 包含 list/stat/watch/read/write/auth | 调用形状统一，第三方库容易包装 | 接口依赖最弱公分母或大量可选方法；通常隐藏全量列举、读取保证、认证复用和协议成本；授权面扩大 | 不推荐作为产品契约 |
| 小型浏览 Interface + 内部能力端口 + 独立 source admission | 各存储共享观察、恢复和 UI；底层保留真实语义；可渐进迁移 HDFS | 需要认真定义覆盖、游标、权限分区及 cancellation；不能省略每个 Adapter 的验收 | **推荐** |

OpenDAL、object_store 或专门的 HDFS/SFTP client 可以位于 Adapter 内；它们不拥有产品的 Root/Entry 身份和 Session Revision。选择同一底层库可以减少重复 Implementation，但不应要求所有协议必须经过同一库。开源事实与取舍见[抽象对比](storage-browser-abstractions-oss-20261029.md)和[同步对比](storage-browser-sync-oss-20261029.md)。

## 2. 分层与双路径，以及独立的格式和 Catalog 方向

```mermaid
flowchart TB
    UI[Explorer / Workbench 投影] --> Browser[Host：StorageBrowser / ObservationCoordinator]
    Browser --> Namespace[Namespace：列举、元数据探测]
    Browser --> Changes[可选 ChangeSource：事件 / 可恢复日志]
    Namespace --> Protocol[Host Protocol Adapter：Local / S3 / HDFS / FTP / SFTP]
    Changes --> Protocol
    Protocol --> IO[Host 受控传输与资源所有者]
    Auth[OperationAuthority / EndpointTrust / 配置与预算政策] -.-> Protocol
    Recognize[独立：格式候选规则] --> Namespace
    Browser --> Recognize
    Catalog[独立：Catalog / 表身份与版本解析] --> Source
    UI -->|显式 Open：opaque selection| Source[独立：Host Source Admission]
    Source --> Worker[Worker：已授权 source access + 格式 Adapter]
    Worker --> Reader[有限 range reader / format leaf]
    Auth -.-> Worker
```

图中的方向表达依赖，不表示 Namespace 可以转成 Worker 读取对象，也不表示 Host 可以调用 Worker 的 reader。这些是职责层次，不要求每个协议都经过完全相同的六层调用栈。Protocol Adapter 的 Host/Worker 部分按构建依赖和授权分开；共享的是政策与非秘密类型，不是跨进程认证 context。不把引擎链接进 Host，也不在 Host 构造通用的远程 `read(path)`。

| 层次 / Module | Interface 对外承诺 | 拥有的状态 | 不承担的工作 |
| --- | --- | --- | --- |
| 1. 产品投影 | Rust 定义的有界 Snapshot/Delta/Status，结构种类、候选格式和可用操作分开 | 展开、焦点、选中、虚拟窗口、滚动 | 协议 timer、凭证、后端 page token、格式读取 |
| 2. `StorageBrowser` | 观察/推进/释放；有序增量、覆盖和恢复 | 目录展示身份、观察租约、页缓存、scheduler、提交序号、dirty 范围 | 猜测 Revision、拥有长期认证状态、表日志重放 |
| 3. `Namespace` / `ChangeSource` | 有界直接子项枚举、指定元数据探测；可选 invalidation/feed | 单次列举会话、provider cursor、有限事件 checkpoint | 文件内容读取、查询执行、自动递归遍历整树 |
| 4. 协议 Adapter | 原生身份、路径语义、能力协商、错误映射、原生请求 | 每次操作的协议会话及受控资源 | 全局 UI 缓存、未经独立政策允许的认证继承、扩大源范围 |
| 5. Operation Authority | 从原 Binding/Connection Revision 取得本次授权；验证精确用途和生命周期 | 本次 Access Lease/Generation、native secret、信任校验结果 | 通过 URL/用户名推断授权等价；静默切换身份 |
| 6. 传输 / 资源所有者 | 限制实际输入、请求、重试、缓冲和 task；stop/drain | Socket/FD、native context、解析器、任务及预算 | 用 future timeout 或缓存命中掩盖未停止的工作 |

### Adapter Registry 与配置

建议 native `StorageAdapterRegistry` 用稳定 `AdapterId` 将**已编入且已采用**的 namespace/source factory 关联到类型化配置。配置按协议使用 tagged union，例如 `S3Config`、`HdfsConfig`、未来 `FtpsConfig`/`SftpConfig`，保留现有 Connection Revision、Mount 和 Credential Binding 的 OCC/更新语义。Mount 保存协议专属非秘密 locator；不要求 FTP/SFTP 填 bucket/region，也不把 HDFS QOP、SSH host key 变成 `HttpsSystemTrust` 的新字符串值。[现有 S3 形状](../../crates/prisena-core/src/application_settings.rs)

registry 可报告 `BrowseQualification` 与 `SourceQualification`，按实际采用/构建/cohort 决定可调用性；禁用的 Adapter 只可展示配置缺失/不可用，不隐式启动访问。配置恢复本身不触发网络或登录，符合 HDFS 已有政策。该 registry 是内部接入点，本提案不增加任意动态代码加载、不复用 format `plugin.json` schema 充当存储插件 schema，也不要求前端枚举每个协议的专有操作。

### Catalog 与 Format 都不属于存储协议层

存储协议回答“这个授权范围有哪些对象，怎样取得已授权字节”；格式回答“字节怎样构成 Parquet/Delta/Iceberg”；Catalog 回答“逻辑表是谁，当前 metadata/版本的权威指向哪里”。三者独立组合。Catalog 的目录页也可使用同样的产品投影与观察机制，但其对象是 namespace/table，不伪装成本地文件路径。

Catalog 返回的位置必须交给 source admission 检查 scheme、端点、Connection、范围和当前可调用的格式操作，不能直接拿返回的 URL 构造任意 client。不同 Catalog 表位置可能需要不同存储授权；连接了 Catalog 不等于获得其全部数据存储权限。目录 marker 只是候选；一个名称为 `metadata` 的目录不会取代 Iceberg Catalog 的当前版本指针。

已有格式发现由 admitted plugin declaration 提供，真正的格式验证和 Session 属于 Worker。现有本地 magic 识别有自己的有限读取许可；远程 S3 discovery 不读 object body，HDFS Host 也没有 DataNode 文件读取角色。新的通用识别规则首先只消费名称、列举事实和有界 marker metadata probe，不能借“探测”扩大远程 Host 的字节权限。[Recognition 契约](../PLUGINS.md#recognition)、[S3 discovery 所有权](../../crates/prisena-core/src/remote_discovery.rs)、[HDFS source Seam 调研](hdfs-source-contract-code-seams-20261026.md)

## 3. 外部 Interface 保持小，复杂度留在 Module 内

以下是讨论用伪代码，不是拟提交的 Rust wire 类型。所有实际跨 WebView/private IPC 的类型仍须由 Rust 定义、生成并验证；原始凭证、provider handle 和 native cursor 不跨 WebView。

```rust
// 产品只能使用本 Window 已授权的 opaque reference。
trait StorageBrowser {
    async fn observe(&self, owner: WindowOwner, intent: ObserveIntent)
        -> Result<ObservationLease, BrowserError>;
    async fn advance(&self, owner: WindowOwner, lease: LeaseId, cursor: ViewCursor)
        -> Result<(), BrowserError>;
    async fn release(&self, owner: WindowOwner, lease: LeaseId)
        -> Result<(), BrowserError>;
}

struct ObserveIntent {
    existing: Option<LeaseId>, // 更新已有兴趣；不是另造一个遗留订阅
    directory: AuthorizedDirectoryRef,
    interest: Interest, // visible / expanded / background；再次 observe 更新意图
    projection: ProjectionRequest, // 有界字段和排序请求，不是任意 backend 查询
    resume: Option<ProjectionCheckpoint>,
    freshness: FreshnessDemand, // cached_allowed / reconcile / reset_projection
}

enum BrowserEvent {
    Snapshot { epoch: ViewEpoch, sequence: Sequence, window: EntryWindow, coverage: Coverage },
    Delta { epoch: ViewEpoch, base: Sequence, sequence: Sequence, patch: BoundedPatch },
    ResetRequired { reason: ResetReason },
    Status { freshness: Freshness, progress: Progress, issue: Option<BrowserIssue> },
}
```

`ObservationLease` 是浏览兴趣的租约，不是可读取任意对象的 Access Lease。它可以存活较久，而内部每一次网络操作都重新遵循原 Binding 的授权规则。`advance` 只推进当前可浏览窗口；不提供传入绝对路径、重新绑定 Connection 或持有客户端认证对象的入口。`release` 仅撤销参数指定且属于该 owner 的租约；共享工作失去最后一个合法租约后取消并 await drain，该 owner 的其他订阅及其他 owner 的合法操作不受影响。

刷新是 `observe` 的 freshness/interest 意图，不需要每个前端页面构造一个 timer。产品保留诊断用显式重试入口，但自动更新和正常恢复不依赖它。相同 Interface 应能测试慢列表、反复失效、游标过期和断网恢复；测试不必穿过它访问内部 cache。

内部划分成少量真正有差异的端口：

```rust
trait NamespacePort {
    fn capabilities(&self) -> NamespaceCapabilities;
    async fn begin(&self, op: NamespaceOperation, scope: AdmittedScope, limits: ListLimits)
        -> Result<ListSession, NamespaceError>;
    async fn probe(&self, op: NamespaceOperation, scope: AdmittedScope,
                   probes: BoundedMetadataProbes)
        -> Result<ProbeResults, NamespaceError>;
}

trait ListSession {
    async fn next(&mut self, demand: PageDemand) -> Result<NativePage, NamespaceError>;
    fn request_stop(&self);
    async fn drain(self) -> OperationSettlement;
}

trait ChangeSourcePort {
    async fn subscribe(&self, op: ChangeOperation, scope: AdmittedScope,
                       after: Option<ChangeCheckpoint>) -> Result<ChangeSession, ChangeError>;
}

// 独立的 source access 路径；只由已通过 admission 的 Worker Adapter 使用。
trait AdmittedSourceFactory {
    async fn bind(&self, grant: DelegatedSourceAuthority,
                  credentials: JobCredentialGeneration, policy: ReadPolicy)
        -> Result<QualifiedReader, SourceError>;
}
```

真实 Rust 实现未必使用这些 trait 或新 crate；可以先以 `prisena-core` 内部 Module 加私有 enum/port 落地。Seam 的价值是让 Local/S3/HDFS 的变化集中，而不是每一层都做 public trait。`QualifiedReader` 的格式侧可继续利用现有只暴露 `len/read_range` 的 `ParquetRandomAccess`；其 authority、Revision、stop/drain、最终验证和预算由 source/Job 所有者保留，不能因 leaf Interface 简单而消失。[已有 Parquet Seam 与 Query settlement](hdfs-source-contract-code-seams-20261026.md#real-parquet-random-access-and-publication-seams)

## 4. 类型要表达差异，不能只有 `supports_list/read/watch` 布尔值

```rust
enum ListingMode {
    NativeContinuation { token_limit: ByteLimit },
    StatefulHandle { session_limit: DurationLimit },
    NonResumableStream { session_limit: DurationLimit },
    BoundedComplete { max_entries: EntryLimit, max_encoded_bytes: ByteLimit },
}
enum ReconnectContinuation { RestartOnly, ReuseValidatedNativeContinuation }
enum ListingConsistency { PinnedSnapshot, TraversalObservation, Unknown }
enum ListingOrder { NativeKeyOrder, ProviderDefined, Unspecified }
enum ChangeMode {
    None,
    Invalidation { scope: ChangeScope },
    Replayable { scope: ChangeScope, retention: RetentionKnowledge },
}
enum ReadPositioning { SequentialOnly, ReopenAtOffset, RandomAccess }
enum ReadPinning {
    None,
    ConditionalValidator { scheme: ValidatorScheme },
    VersionSelection { scheme: VersionScheme },
    AdmittedSnapshot { scheme: SnapshotScheme },
}
```

这些是不同轴，不能用一个强弱排序替代全部语义。FTP 的数据流与 SFTP 的目录 handle 都可向 UI 提供有界窗口，但不是同一个原生会话类型，断线后默认都要重新列举；原生 continuation 是否可跨连接复用也要由 Adapter 验证。例如可 seek 的 reader 可能没有任何内容版本保证；有版本 ID 的存储也不等于目录多页列举是事务快照；返回排序名称不等于支持按任意字段全局排序。

| 必须保存的事实 | 设计要求 |
| --- | --- |
| 原生目录、对象 prefix、Catalog namespace | kind 明确；同名对象与 prefix 不合并；不把 prefix 当持久目录实体 |
| 原始 locator/name、可选 stable object ID | Native 端保留原字节与原生比较语义；显示文本不是权威 key；不使用 lossy 路径作授权 |
| 列举模式、顺序、完整性与自然返回字段 | 随具体 Adapter/端点能力保存；`max_entries` 是实际 admission 限制，不是收完全部结果后的检查 |
| changefeed 的范围、重放、缺口与 retention | 没有 feed 也能由 coordinator 自动校准；有通知不推导能完整重放 |
| byte read 的 positioning/pinning/验证方式 | 在 source access 独立建模；不从 Namespace capability 自动生成可读 grant |
| required configuration、trust、authentication profile | 类型化并按协议区分；S3 HTTP policy 不复用于 SSH host key 或 HDFS QOP |
| qualification | 记录支持声明、服务端协商结果、Prisena 已采用源/构建 cohort、原生验收范围；不能折成一个 `supported=true` |

能力需来自 Adapter 的已实现语义、有限协商与验证结果，并绑定 Connection Revision 和 capability epoch。`Unknown`、`Unsupported`、`NotQualified` 分开：前者可能可探测，第二个不能调用，第三个即使协议/库可用也不向产品开放。配置改动、服务端变更、客户端 source/build 变化可能使旧能力失效。Capability 是计划依据，实际操作仍要验证响应和授权。

### 浏览指纹与读取 Revision

浏览器保留 `ObservedFingerprint`：可选 size、mtime、provider validator、原生 ID 及其来源和精度。它用于决定是否重探测、提示可能变化；未知值不补零，ETag 不叫内容哈希，mtime/size 相同不证明内容相同。

`TargetRevision` 只由独立 source admission/Worker 的具体 source policy 建立。它可能要求条件读取、明确版本、受检查 snapshot 或其他已决策且经过验证的 witness；合格表示满足该 source-specific policy 的已声明保证，不表示所有后端一律具有不可变快照。现有本地 FD/witness 也不能被概括成不可变内容保证。弱指纹不能被 cast 成 Revision；最终 stat 一致也不能普遍证明中途没有混合版本读取。FTP/SFTP 后端即使可浏览且可范围定位，仍可能因未建立合格 Revision 而暂不开放 live Preview/Query。HDFS 的 source policy 尚在独立推进；本设计不选 snapshot-only、closed-live 或任何新 witness 保证。[HDFS Revision 候选研究](hdfs-snapshot-source-admission-20261027.md)

## 5. 所有权、游标、取消和失败恢复

### 五类生命周期必须分开

| 对象 | 所有者 / 生存期 | 失效规则 |
| --- | --- | --- |
| Connection Revision / Binding | Registry，明确配置及凭证引用 | 不可将旧操作移动到新 Binding；编辑/撤销遵守现有 fence |
| Mount authority epoch | Root/授权范围 | root 身份或授权变化使关联引用失效；普通目录增删不改变它 |
| ObservationLease / ViewEpoch / sequence | coordinator 与具体 Window owner | UI 重订阅或 projection reset 可改变 view epoch；sequence 有序、可检查缺口 |
| ListingSession / listing cursor | 单次有限枚举操作 | 绑定 parent、query、能力、列举代次和原操作；中断或失效后不可猜测续传 |
| ChangeSession / change checkpoint | 变化来源及原操作授权 | 只表示消费位置，可能过期/有缺口；不是 listing cursor 或 Session Revision |

还有独立的 Session/Job/Generation：浏览自动更新不会改写它们。UI 的 `ViewCursor` 是 Host 持有状态的 opaque 投影/枚举引用，不是远端服务器 token，也不授予 source read authority；provider continuation 只是其内部内容之一。一个列表 snapshot 的 sequence 和变化日志的位置也不能互换：初始扫描期间必须缓冲/记录相关 invalidation，扫描提交后再核对；有真正可重放日志时才按它的契约接合 feed 与基线。

完成、截断、错误和取消要明确区分。只有一个符合 Adapter 契约的完整覆盖，才能产生该范围的缺失候选。对无跨页 snapshot 的遍历，确认删除还可能需要定点 probe 或下一轮复核。第一页没看见、收到 permission denied、达到预算、游标失效，都不能发布“该条目已删除”。同样，轮询已知条目的 stat 不能发现任意位置的新条目，必须轮转遍历整个已观察范围。

### 取消必须到达真实资源

每个操作持有取消、deadline、预算、Connection/Binding correlation 与资源 owner。流程为：预留状态 → 锁外 I/O → 锁内验证仍为当前操作 → 提交投影。旧响应、过期 operation ID 或失效 authority epoch 不得发布。目录之间可以并发，同一目录只有一个提交中的 reconciliation，后续 dirty 合并而不启动无界重叠请求。

`request_stop` 非阻塞地停止继续派发；随后 `drain` 等待实际 tasks、stream、socket/FD 和解析工作退出。释放 future 或超时只是控制流结果，不算 drain。stateful listing 需要显式关闭目录 handle/数据通道；原生 page token 不保证无需清理。队列溢出可以合并为 scope invalidation 或 `ResetRequired`，但不能静默丢失更新后仍报告 current。单次 drain 的资源结算、缓存值最后 Drop、Job account-zero 依然是不同事实。

错误采用带上下文的分类而非字符串匹配：`Offline/Transient`、`Throttled(retry_after)`、`AuthenticationRequired/Expired`、`PermissionDenied`、`TrustRejected`、`SourceGone`、`Unavailable(UnknownCause)`、`CursorExpired`、`CapabilityChanged`、`BudgetExceeded`、`MalformedPeerResponse`、`Cancelled`。只有后端响应足以证明不存在，才使用 `SourceGone`；FTP 的 `550` 可同时表示不存在或无权限，必须保留不确定性，不能据此删项或写 negative cache。[RFC 959 §4.2.1](https://www.rfc-editor.org/rfc/rfc959.html#section-4.2.1) 具体错误只带已脱敏的 endpoint/scope 标识；禁止 secret/token/native key bytes。常见恢复对应如下：

| 分类 | 自动处理 | 产品事实 |
| --- | --- | --- |
| 暂时网络失败/限流 | 有界退避与 jitter，保留原进度/可用缓存，恢复后校准 | 上次成功观察时间与当前落后状态 |
| cursor 过期/feed 缺口 | 自动重建受影响范围，旧投影暂留并标记 | 正在校准，不是假空目录 |
| 凭证锁定/认证过期 | 停止产生需要新凭证的操作，授权恢复后继续 | 需要认证；不循环弹 native 密码框 |
| 权限/信任拒绝 | 终止受影响操作，不按网络故障无限重试 | 确切拒绝；不能误判目录不存在 |
| budget/capacity | 降低频率、回收无兴趣页、公布覆盖范围 | 部分可浏览/未完成；不报告完整同步 |

## 6. 共享调度和缓存不等于共享认证

进程级 scheduler 可以公平分配预算、合并 dirty 范围并回收页；元数据缓存可以在已分别验证同一授权分区的 owner 间共享。**这些共享本身不授权保存跨操作的认证 context 或复用另一个操作的已认证连接。** 仅凭同一 URL、用户名、Connection ID 或路径都不足以证明认证等价。

HDFS 的已接受政策明确禁止跨操作 credential cache，并要求每个 discovery/check Access Lease 操作、每个 reading Job 从原 Binding 新取授权；通用 Interface 必须保留这一约束。未来 FTP/SFTP 是否允许经过隔离的认证连接池，是各自尚待决定的 credential/trust/lifetime 政策，通用 Interface 既不自动允许，也不预先永久禁止。初始安全实现可限定操作内复用；如果另行允许池化，每个新消费者仍需独立授权、精确 Binding/Connection/trust correlation、scope 检查与 expiry/revocation fence，并证明取消一个消费者不会损害其他合法使用者，也不会延长原认证权限。

缓存键至少含 Connection Revision、Binding/授权分区、Mount identity、原生 directory identity、projection/query 和能力代次。Native 缓存不能直接把一个 Window 的 opaque reference 给另一个 Window。缓存命中也要通过当前 owner 和 revocation 验证；重新联网则是新的操作，需要新的合法授权。默认不做跨 owner 的网络操作合并；只有定义了同一 operation ownership、各订阅者都合法且共享不会延长 credential 生命周期时，才允许在该次操作内部合并重复工作。

连续目录浏览与单次原生列举并非一回事：stateful stream 可以在有限 `ListSession` 内继续消费，但不得为保持一个观察订阅而无限延长认证。credential expiry 阻止新的派发、retry 和需有效 Generation 的 cache 使用；已经派发的请求遵守既有完成规则，不因 expiry 本身追溯取消。取消、owner release、revocation 和 operation deadline 分别执行各自的停止与晚结果规则，随后完成实际 drain；不能把这些情况合并为一律立即关闭共享通道。下一次操作需要符合原 Binding 与协议政策的新授权，若协议没有独立可恢复 token，就重启扫描并使用稳定展示 ID 消化重复结果。连续滚动不能变成保活旧凭证的机制。

本地的 FD/根目录授权、S3 的静态 Generation、HDFS 的 token 流程、未来 SSH 的 host-key/private-key profile 各自保持协议专属规则。端点策略覆盖协议派生的连接：HDFS 的 NameNode/DataNode 接点、FTP 的控制/数据端点，以及 SSH host/port/trust revision；服务端返回一个地址不等于客户端已获准访问它，HDFS Host 仍无 DataNode 文件读取角色。Vault Lock 仍只阻止后续获取，不追溯召回已发放的材料；显式撤销、expiry 和 owner cancellation 分别执行各自的 fence。[现行 credential policy](../CREDENTIAL_VAULT.md)、[ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md)

## 7. 各存储怎样落入相同结构

此表是接入设计，不能当作支持矩阵。FTP/SFTP 的协议事实已由[FTP/FTPS 笔记](storage-browser-ftp-ftps-20261029.md)和[SSH/SFTP 笔记](storage-browser-sftp-ssh-20261029.md)核实；具体客户端、采用版本、服务端扩展和字节/任务边界仍须独立原型验证，不沿用 S3/HDFS 的验收。

| 存储 | Namespace Adapter 的形状 | 自动同步默认 | 独立的 source/read 限制 |
| --- | --- | --- | --- |
| Local | 受授权 Root 的直接子项流；保留真实名称、目录身份与 no-follow 规则 | watcher 促使失效 + 有限周期核对；溢出/休眠恢复补扫 | 已有 descriptor/source policy；浏览身份仍要防替换，不能静默接纳新同路径 Root |
| S3 / S3-compatible | delimiter + 原生 continuation；prefix 与 object 并列；metadata 使用自然返回字段 | 自动轮转校准；有已配置通知时作加速 | 具体 endpoint 的条件/版本读取保证独立资格化；不能把 AWS 保证扩展到所有兼容端点 |
| HDFS（进行中） | NameNode metadata/listing；只映射经检查客户端实际支持的能力 | 首先允许自动校准；inotify 仅在客户端、权限、范围和 gap 恢复均证实后增加 | Host 不读取 DataNode 字节；Worker token-only；source witness、cipher、pin/build、native acceptance 均保持独立 gates |
| FTP / FTPS（未来） | MLSD 为单目录流，无可移植续列 token；需数据 EOF 和最终控制回复共同确认；facts/offset 能力按协商结果提供 | 普通轮转校准，无标准通用 feed；中断后重新列举 | REST 是起点，不含终点和版本条件；有限读取后协议清理/额外字节独立计费；控制与数据通道 trust 分开；不默认全文件下载 |
| SSH/SFTP（未来） | 普通 SFTP v3 为 OPENDIR/READDIR/CLOSE handle；断线不能按旧 handle 续列；字段/扩展按协商结果提供 | 普通轮转校准；扩展变化源单独接入 | offset/length 读取无可移植条件 Revision；SSH 传输不等于文件能力；不默认 shell/脚本/代理；host-key policy 单独决策 |

SFTP 与 FTP 不合成一个 `RemoteFilesystem` 的固定语义：它们可以共享 coordinator、统计、有限元数据结构和恢复规则，但仍有不同的连接/认证/信任和协议会话。将来 SMB、WebDAV 等也按这个方式新增 Adapter，而不是修改 Explorer 或格式插件枚举所有存储。

### HDFS 与通用化并行推进

已有 [ADR-0210](../decisions/0210-choose-checked-native-hdfs-and-bundled-kerberos.md) 选择受控 native Rust 路线与应用交付的 MIT cohort；[ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md) 选择 native keytab import、Host mint/renew 和 per-Job token-only Worker。通用化必须适应这些已接受政策，不能为了复用抽象切换 WebHDFS、ambient Kerberos cache、跨操作 token cache 或 Host DataNode reader。

建议 HDFS 仍按其既有 issue/证据 gates 推进，同时明确两个可独立实现的接点：

1. **Host Namespace 接点。** 每个 Host discovery/check Access Lease 操作从原 Binding 取得新授权；engine-free NameNode 操作进入 `NamespacePort`。长寿命观察只保存原 Binding 的非秘密引用。将 list、marker status、错误和有限 parser 归约为通用目录事实；不把后续字节读 client 放入 Root。
2. **Worker Source 接点。** 独立 delegated source form、per-Job typed token、已决定的 Revision witness、有限 range reader 和真实 stop/drain。与 Host 共用非秘密 locator/协议类型并不允许共用已认证 client。先完成 source 与保护/凭证 gates，再声明对应 Open/Preview/Query 可调用。

HDFS 第一批验收仍是规定 macOS/Hadoop/拓扑范围内的 standalone Parquet；浏览器能在 HDFS 上看见 `_delta_log` 或 `metadata`，也不会据此增加远程湖仓读取范围。HDFS 的方案/实现不得等待 FTP/SFTP 客户端选型全部完成；先在现有代码旁提供符合目标 Interface 的 Adapter，待 Local/S3 迁移后替换临时桥接。临时桥接只转换目录事实与 owner 引用，不包裹万能 client。

## 8. 性能来自有限工作和可调度的进度

统一 scheduler 管理每 Connection/Root/目录的并发、请求/字节、认证成本、parser 内存、FD/socket、cursor、事件、识别和队列预算。首次可见列表优先，后台大目录持续得到小份额，不能被频繁前台变化永久饿死。列举、marker probe 和 retry 都计入实际消耗；响应体上限必须在读取/解码和分配前执行。[当前 S3 完整 body 后检查的限制](../S3_REMOTE_READING.md) 不能作为新 Adapter 的可接受模板。

不要把“每 2 秒刷新”写成所有协议的固定契约。HDFS 每操作的强认证/token 流程、FTP/SFTP 的会话建立、远端 RTT、目录规模与限流都有成本；应测量首批延迟、完整一轮时间、认证次数、list/stat 请求、实际字节和峰值保留量，再选择自适应周期。无 changefeed 时，目录新增的最坏发现时间至少受完整遍历周期约束。

缓存先以有界内存页为目标：页外只保留有限摘要/身份信息，必要时允许重新访问；大目录继续浏览需要清晰的页回收和重定位策略。不能为了稳定 ID 暗藏一个永久保存全部远端条目的 map。要全局排序/搜索百万条目，需要后端支持或单独受限索引；索引的存储隐私、失效和容量是另一个明确的设计选择。

湖仓候选探测只在有限兴趣范围内触发，优先复用已有父目录事实和合并重复 marker probe。negative cache 的依赖是目录观察事实和规则版本；限流/拒绝/超时不能缓存为不存在。候选命中率和探测请求放大应单独测量。

## 9. 迁移顺序与每个 Adapter 的进入门槛

| 阶段 | 产物 | 完成标准 |
| --- | --- | --- |
| A. 固定观察契约 | 稳定展示身份、每目录 sequence/coverage、锁外 I/O、受控 cursor | Local/S3 现有浏览行为不退化；重复/乱序/取消/部分列表不会错误删项 |
| B. 迁移 Local/S3 并自动同步 | 两个实际 Adapter，统一 coordinator；watch + 轮转校准 | 自动恢复、root replacement、事件 overflow、动态多页列举、大目录内存预算的实测证据 |
| C. HDFS 对接并行交付 | Host Namespace 与 Worker source 各自通过已有 HDFS gates | 单独标明浏览资格、文件读取资格和 native cohort；不得以某一路通过代替另一条 |
| D. FTP/FTPS、SSH/SFTP 受限试验 | 各一个有界只读 namespace Adapter 与完整能力记录 | 认证/trust/source 选型得到明确决策；取消及资源结算可证；能浏览不自动开放 live read |
| E. Catalog 与湖仓扩展 | 逻辑表发现、当前版本解析和 storage admission 协作 | 逐格式/存储/Catalog 明确组合资格；不创建通用“发现即授权”捷径 |

每个新 Adapter 至少交付以下记录和检查：

1. **语义**：原生 locator、编码/比较、目录实体或 prefix、链接/特殊项、授权包含、rename/replacement；真实的分页模式、顺序、完整性和元数据来源。
2. **资格**：上游 source/version/build、协商扩展、选中 cohort、依赖特性；“协议宣称支持”“客户端实现”“应用已验收”分列。需要新的不可逆依赖/权限/安全政策时再按仓库流程形成 ADR。
3. **认证与信任**：native secret 输入、原 Binding 关联、每操作/Job Generation、端点和 host/certificate policy、拒绝降级、连接复用范围；不读 ambient config。
4. **预算与生命周期**：分配前输入上限、实际请求/重试/读取统计、全部任务与句柄 owner、取消/断连/drain/late response、有限 cleanup；无全量收集伪分页。
5. **同步**：变化来源语义、checkpoint gap、权限失败、轮转进度、断网/休眠恢复、多页写入、文件与目录替换；保留可信旧投影并公布 freshness。
6. **读取资格**：能否 seek/range、真实 Revision/witness、final fence、source changed、Query settlement；不能从目录元数据推导安全 byte access。
7. **产品和 gates**：生成 wire、Host engine-free、可用操作准确、Browser Mock 与 native 证据分离；测试轻/暗/最小窗口并更新 owning docs。协议 Fixture 不等于应用 native 验收。

最大设计风险是为了“通用”隐藏真实差异：隐藏全量物化、把弱指纹叫 Revision、把共享 scheduler 变成共享认证池、把 HDFS token-only 降为任意远程 client、把 marker 命中当表版本。推荐结构用少量可测试 Interface 集中这些复杂度，同时让不满足资格的组合明确保持 unavailable。

## 检查与范围

本文只新增设计文档，未改代码、schema、依赖、source pin、凭证或已接受 ADR。代码事实来自所链接的当前仓库实现；协议与开源设计参考沿用配套一手资料笔记；FTP/SFTP 尚无客户端采用或 native 支持的断言。本文没有性能 benchmark、协议运行结果或新 native acceptance。
