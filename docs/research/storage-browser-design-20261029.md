# 通用存储浏览器：现状、开源对比与演进建议

日期：2026-10-29，同日补充 HDFS 进行中接入及 FTP/FTPS、SFTP/SSH 的分层设计。代码基线：`d9c769852e4cfeb85a9fc008fbd527280a70ee67`，并读取当前工作区的 HDFS 政策记录与 source seam 调研。本文是调研与设计建议，不是已接受 ADR、实现计划承诺或 native 验收记录。未修改应用代码、依赖或现有政策。

## 结论

建议采用 **分层、双路径的存储架构**：Host 的 Storage Browser 模块统一有界目录观察、增量投影、缓存、同步和识别调度；真正的文件读取经 source admission 交给 Worker 的 Source Access 模块。正在进行的 HDFS 接入与现有 Local/S3 一起约束这个设计；未来 SFTP、FTP/FTPS 等通过协议 Adapter 接入。格式插件与 Catalog 保持独立语义。通用的是生命周期、有限工作和观察/恢复协议，各存储的身份、排序、分页、授权和一致性差异必须保留。

通用层不能只有 `list/read/watch` 三个方法：FTP 的目录流、SFTP 的连接内句柄和 S3 的服务端 token 具有不同恢复成本；SSH 是安全连接协议，通常通过其 SFTP subsystem 提供文件访问；远程 shell 或 agent 是另一种需要单独选择的模式。**能浏览、能按偏移读取、能维持 Prisena 所需的源版本保证，是三个独立能力。**

核心目标是：本地快速跟随外部变化；远程在正常联网、授权有效和预算允许时自动更新，无需用户按刷新。所有来源都显示真实的覆盖范围和最近校准状态。没有推送或变更日志的远程存储，不能同时承诺任意大目录、极低请求成本和固定秒级完整同步。

本文的“同步”指浏览视图跟随外部变化，不涉及文件复制、双向同步或修改远程存储。目录同步也不推进已经打开的 Inspection Session/Run 的 Revision。

详细一手资料：

- [存储抽象、OpenDAL、object_store、rclone 对比](storage-browser-abstractions-oss-20261029.md)。
- [VS Code、Watchman、Syncthing、本地与远程同步证据](storage-browser-sync-oss-20261029.md)。
- [分层架构与 Interface 设计](storage-browser-layered-architecture-20261029.md)：本次完善后的架构主文，包含 Host/Worker 双路径、生命周期、能力和接入步骤。
- [SFTP/SSH 协议与开源实现](storage-browser-sftp-ssh-20261029.md)。
- [FTP/FTPS 协议与开源实现](storage-browser-ftp-ftps-20261029.md)。

## 0. 扩展范围与接入原则

| 来源 | 当前状态 | 必须在通用设计中保留的差异 |
| --- | --- | --- |
| Local | 已有目录浏览与本地源读取 | 目录迭代器、FD 身份、OS 事件、no-follow 与路径替换 |
| S3-compatible | 已有有界浏览及受限 Parquet 远程读取；发布验收独立 | prefix/object 双重结构、opaque token、条件读、服务端能力差异 |
| HDFS native | 正在进行；路线/凭证政策已记录，应用接入和 native 验收仍有 gate | NameNode 元数据、DataNode 读取、Kerberos/逐操作 token、NN/DN 独立保护与生命周期 |
| SFTP over SSH | 本次设计覆盖，未采用依赖或实现 | host key 信任、SSH channel、READDIR handle、offset READ、无通用强版本/监听 |
| FTP / FTPS | 本次设计覆盖，未采用依赖或实现 | 控制/数据双连接、MLSD 数据流、REST 起点、无通用条件读/监听；TLS 保护需覆盖两通道 |
| SMB / WebDAV / 其他对象存储 | 使用相同接入准则，尚未专项验收 | 各自协商 namespace、change feed、锁/validator、路径和认证语义；不从 scheme 推断支持 |

HDFS 不是一个新格式插件，也不等同于 `RemoteProxy` 现有 S3 实现换一个 URL。其实际改造点包括 Connection/Mount 配置、opaque source grant、按来源判断操作是否可调用、Parquet reader backing 和工作清理；见 [HDFS source seams](hdfs-source-contract-code-seams-20261026.md)。协议实现进展与本通用层并行，阶段一就要用 HDFS 的契约验证设计，不要求它等待 FTP/SFTP 实现。

来源组合不应形成 `ParquetSftp`、`DeltaFtp` 等组合插件。格式要求读取能力，源接入给出已验收能力，二者在 source admission 时匹配；不满足时可保留目录浏览与候选标识，显式说明暂不可 Open/Query。不能由 `read(offset,len)` 的形状推导不可变快照，也不默认将整文件下载为隐藏 fallback。

## 1. 当前实现：已有很好的有界发现基础，尚无持续观察模型

| 方面 | 当前事实 | 对设计的含义 |
| --- | --- | --- |
| 生命周期 | Root 是 discovery，不拥有 Session；刷新/关闭 Root 不关闭已打开 Tabs | 保留；浏览投影可变化，检查证据保持原 Revision |
| 存储接入 | `RootSource` 直接区分 Local 和持有 `S3DiscoveryClient` 的 Remote | 已有两个真实 Adapter，适合提取 seam；未来 HDFS 不应再扩散分支到 UI |
| 分页 | 默认 100、最大 500 条；本地持有 `ReadDir` continuation，S3 使用 delimiter 与 opaque continuation token | 已是增量读取，不必先全量扫描再显示；不能假定每个后端都有无状态 page token |
| 总量 | 本地每目录扫描 10,000、保留 5,000；每 Root 最多 256 目录、20,000 条目、1,024 cursor | 目前是截断式发现；虚拟化不能解决超限目录的可达性，需要有界缓存与继续浏览策略 |
| 并发 | `list` 和 `recognize` 持有 Root mutex；远程请求的 `runtime.block_on` 也在锁内 | 慢请求阻塞同 Root 其他操作；未来监听/分页/识别必须锁外 I/O、锁内验证提交 |
| 更新 | 重新列举 Root 增加 generation；fresh listing 删除旧子树/cursor并重新 mint entry ID | 不能直接定时调用现有刷新实现持续同步 |
| 本地识别 | 来自 admitted plugin declaration；文件扩展名/magic、目录 literal marker；结果是 candidate | 无需 Worker 启动即可发现；必须保持轻量与权限检查 |
| 远程识别 | 当前仅扩展名，目录直接 `NotTarget`；Delta/Iceberg 声明仅 `localDirectory` | 远程湖仓识别与可打开性均不能声称已经支持 |
| 变更指纹 | 远程 directory entry 仅保留 name/path/kind，没有 list 返回的 size/mtime/ETag | 同名对象替换无法靠当前列表投影表达；需要保留 provider 原生可选事实 |
| UI | Explorer 已有虚拟化、键盘 roving focus、展开与滚动保留 | 重用 UI；优先改 Host 数据模型和更新协议 |
| 自动更新 | 当前前端监听 Connection registry 变化；未发现目录 watcher 或内容 freshness scheduler | Connection 同步不等于文件内容同步 |

代码入口：

- [`workspace_root.rs`](../../crates/prisena-core/src/workspace_root.rs)：常量第 16 行附近；`RootSource`、`SelectedWorkspaceRegistry::list/recognize`、`remove_listing_descendants`、`RemoteRecognition`。
- [`remote_discovery.rs`](../../crates/prisena-core/src/remote_discovery.rs)：`RemoteDirectoryEntry`、`list_directory`、`object_exists`、`prefix_has_object`、`parse_object_list`。
- [`workspaceRootReducer.ts`](../../src/workbench/workspaceRootReducer.ts)：`finishWorkspaceEntryLoad`、`carryRecognitionForward`、`appendUniqueWorkspaceEntries`。
- [`WorkspaceExplorer.tsx`](../../src/components/explorer/WorkspaceExplorer.tsx)：第 655 行附近的 flatten/virtual window。
- [`useWorkspaceSources.ts`](../../src/workbench/useWorkspaceSources.ts) 与 [`nativeInspectorApi.ts`](../../src/api/nativeInspectorApi.ts)：Root/recognition 调用和 Connection 监听。
- [现有生命周期](../ARCHITECTURE.md#workspace-session-and-run-lifetime)、[格式识别](../PLUGINS.md#recognition)、[源权限和 Revision](../PLUGINS.md#bounds-and-authority)。

**值得单独验证的现有契约不一致**：native fresh 子目录列举重新生成 ID；前端在首段仍有 nextCursor 时按 entryId 合并旧、新条目；`tests/inspector-workspace-state.test.ts` 的 partial cursor-less re-list 测试却假定同页保留旧 ID。源码推导存在重复/旧引用残留风险，未作 native 复现，不能当作已确认用户可见缺陷。它足以说明自动轮询前必须定义替换/合并语义。另一个风险是 `carryRecognitionForward` 按显示路径沿用旧识别，持续同步必须把它绑定到节点变化证据，不能仅凭同名。

当前 S3 discovery 的 8 MiB 是收完整 body 后的接受上限，不是读取中或分配前硬上限；[远程文档](../S3_REMOTE_READING.md) 已明确此限制。增加后台请求时，应一起补有限流式 body/parser 和实际字节统计，不能套用旧实现的验收结果。

## 2. 开源方案：分别借鉴，不寻找一个包包办全部

| 项目 | 借鉴点 | 对 Prisena 的取舍 |
| --- | --- | --- |
| VS Code | scheme 对应 provider，文件操作与变化事件统一入口；watch 按资源/需求管理 | 借鉴 provider + file service + event model；完整数组式 `readDirectory` 不适合直接承担百万对象分页 |
| Apache OpenDAL | 多存储 Operator、能力声明、流式 lister、并发/重试等层 | 适合作为以后新增存储 Adapter 的候选；不提供应用级 freshness、目录身份或湖仓当前版本权威 |
| Apache Arrow Rust object_store | 对象存储、range read、条件请求、流式 listing；当前锁定版本已有可选分页扩展 | 与既有 Rust/DataFusion 图更近；优先评估，不能直接替代本地/HDFS/目录同步模型 |
| rclone VFS | 目录缓存、可选 ChangeNotify、变更驱动失效 | 借鉴缓存和失效，避免把所有后端都视作支持通知；ChangeNotify polling 并非任意后端自动获得变更能力 |
| Watchman | clock/since、subscription、fresh-instance/reset | 借鉴“增量可失效，失效后重建”的协议；不要求 macOS 用户额外运行 daemon |
| Syncthing | watcher 加周期扫描；事件批处理、校准恢复 | 借鉴两条更新路径协作；不引入文件复制、块哈希或双向冲突处理 |
| KDE KIO / KCoreDirLister | 协议操作分批交付，目录模块计算增删改，再交 UI | 与分层观察模型最接近；其协议 Worker 不等于 Prisena 格式 Worker，远程自动更新也不能一概假定 |
| Commons VFS / fsspec / GIO | provider 能力、独立监控、缓存失效、可选异步 | 学习分工；全量目录数组、缓存 TTL 和通用 monitor 方法都不保证自动有界同步 |

上述事实与一手来源逐项列于配套笔记。选择建议：先在现有 Local/S3 和 HDFS 进行中的实际契约之上建立自己的小 Interface；object_store 仅作为对象存储 Adapter 候选，OpenDAL 作为多协议实现候选，专用 SFTP/FTP 库同样可以接入。用相同目录、随机读、取消与授权测试决定各 Adapter 的实现库，不要求一个库统一承包所有协议。

## 3. 建议的模块与 Interface

```mermaid
flowchart TD
    UI[Explorer：虚拟列表、展开、选中] -->|观察范围 / 加载更多 / 释放| Browser[Host Storage Browser]
    Browser --> State[有界目录投影与按目录提交]
    Browser --> Sync[监听、自动校准、预算与取消]
    Browser --> Recognition[声明驱动的候选识别]
    Browser --> Storage[Host Namespace / 可选 ChangeSource Interface]
    Storage --> Local[Local：枚举与 OS watcher]
    Storage --> S3[S3：delimiter listing]
    Storage --> HDFS[HDFS：进行中的 NameNode Adapter]
    Storage --> SFTP[SFTP：SSH 内的目录 handle]
    Storage --> FTP[FTP/FTPS：目录数据流]
    Catalog[可选 Catalog Adapter] -->|表身份与当前 metadata 指针| Discovery[表发现与版本解析]
    Recognition --> Discovery
    UI -->|显式 Open，opaque reference| Authority[现有 Host source admission]
    Authority --> Access[Worker Source Access：按协议限定的读者]
    Access --> Worker[格式插件：验证与 Revision-bound Session]
    Policy[连接配置 / endpoint 信任 / 每操作授权 / 有限调度] -.约束.-> Storage
    Policy -.独立授权与实现.-> Access
```

Browser 的外部 Interface 只要求调用者：

1. **Observe**：提交授权 Root/目录引用与 interest（当前可见、展开、最近访问），得到有界首段及 subscription。
2. **Extend**：提交 opaque cursor 获取下一段；优先级提升/视图恢复作为观察意图交给同一模块。
3. **Dispose**：释放观察；共享底层监听由最后一个合法使用者释放。

模块内部负责缓存、页大小、退避、错误恢复、变更合并和识别，不让 React 管理每个目录的 timer。显式 Open 仍走现有 source authority，不是这个 Interface 的通用 `read(path)`。底层 Storage Adapter 提供 bounded enumerate、stat/probe、可选 change source 等能力；range reader 留在已授权的源读取路径，避免浏览权限自动变成文件读取权限。

能力描述需要区分：本地目录/对象 prefix/目录实体、可选稳定 object ID、listing 顺序、原生 cursor 或持有迭代器/数据流、分页是否有快照保证、可用 metadata 字段、可恢复 change feed/仅通知/无通知、条件读取、限流信息。不存在的能力必须明确未知或不支持，不以空字符串、假 ETag 或假 revision 补齐。

能力必须同时回答：实现有没有、与这个服务端协商到没有、当前配置/授权允不允许、这个构建和调用路径有没有验收。它们不是一个 `supportsRemote: true`。SFTP 重新连接后原目录 handle 失效，FTP 中断目录流后通常要重新扫描，UI 的“加载更多”因此应绑定 native 枚举会话而非伪造后端 token；详见两份协议笔记。

### 3.1 身份与更新协议

必须分开四件事：

| 字段概念（提议名） | 含义 |
| --- | --- |
| mount/authority epoch | Root 绑定及授权改变时失效；普通目录变化不更换整个 Root epoch |
| catalog node ID | Host 生成的稳定展示身份，按原始 backend key/name、kind 与父身份维护；不授予 Open 权限 |
| directory listing epoch + sequence | 一轮枚举及该目录投影更新顺序；用于 cursor、并发响应和 patch 校验，不冒充存储快照 |
| source Revision | 真正 Open 后由既有 native admission/格式适配器冻结的源版本 |

原始 key/name 与显示字符串分离；不能使用 lossy UTF-8、路径大小写归一化或展示路径作为权威键。S3 同名对象与 prefix 可以同时存在，kind 必须进入身份。rename 只有后端提供充分身份/配对证据时才保留同一节点，否则呈现删除+新增；inode 重用和路径替换不能继承旧读取权限。

当前 Workspace 浏览仍有基于路径的 containment 检查，不等同于 Open 已有的 descriptor-relative no-follow 保证。新 Local Adapter 应单独设计目录持有、重验证与拒绝链接/特殊文件的规则，并做路径替换竞态测试；不能因为 Open 已通过验收，就声称 watcher 后的所有浏览探测同样安全。

提议推送：`Snapshot`、`Delta(upsert/remove)`、`ResetRequired`、`SyncStatus`，携带 subscription、epoch、baseSequence/sequence 和 coverage。前端发现序列空洞、旧 epoch、丢弃的队列段时主动请求新投影；不会猜测补丁或轮询 Worker Job。新 wire 由 Rust 定义并生成 TypeScript 验证器。

锁内只读取计划/预留状态和提交结果；远程 I/O、目录扫描、识别都在锁外。提交再次比对 Root/目录 epoch、request ID、授权是否仍有效。取消或旧响应不得发布，也不能偷走另一个调用者的 cursor。每个目录一次有效 reconciliation；并发 Observe 合并同一合法请求。

### 3.2 缓存与背压

缓存键至少包含 Connection ID/Revision、挂载范围、授权分区、原始目录身份、查询和 listing epoch。跨 Window 的去重仅限已分别授权的等价范围；一个 Window 不取得另一个 Window 的 opaque reference。缓存不是凭证来源，每次新远程访问仍走现有 Access Lease 规则。

这里的共享调度、请求合并和非秘密元数据缓存，不等于共享已认证连接。HDFS 保留每操作/Job 新授权与非刷新 Generation；SFTP/FTP 连接状态、目录 handle、in-flight packet 和取消清理都归属于明确的操作域。未来允许复用的认证连接必须额外绑定 Connection Revision、endpoint trust、身份与授权生命周期，并证明取消隔离；不能仅按 hostname 建全局连接池。长期观察订阅也不能伪装成一个永不结束的 Access Lease。

第一阶段采用内存有界缓存；容量紧张先回收无观察者、已折叠目录的页。为条目、字符串字节、cursor/FD、event queue、并发请求和识别工作分别定限。overflow 丢增量时必须留下 `ResetRequired`，不能悄悄丢失更新。后续若引入磁盘索引，需要单独讨论路径隐私、权限变化、过期和清理政策。

“继续浏览更大目录”不能简单放大 5,000/20,000 常量：使用页回收、显式可达的继续/重定位行为和覆盖提示。需要全局名字排序、任意定位或搜索百万项时，要么后端支持相应顺序/查询，要么先构建索引；局部排序不能标成全目录排序。无原生顺序的本地目录，首屏增量显示与完整全局排序是需要明示的取舍。

## 4. 自动同步：事件加速，校准兜底

### 4.1 本地

先安装 watcher 并开始缓冲事件，再进行初始扫描；扫描中被标脏的目录重新校准。按目录合并事件、去抖后补读受影响条目；文件内容修改也要使格式识别/指纹过期。rename、原子替换、父目录删除、跨目录移动和同名重建都需要覆盖。

watcher overflow、sleep/wake、服务重启或无法确定事件覆盖时，保留旧视图并标记正在校准，在重新验证原授权的 Root 身份、包含关系和 no-follow 访问后自动重建受影响范围。root replacement、卷重新挂载或路径变成链接时不能静默转向替换对象；原授权身份不再成立则暂停，要求重新授权。网络卷即使挂载为本地路径，也不能承诺与 APFS 相同的事件可靠性，应降级为轮询。macOS FSEvents 本身不是不可丢失日志；Apple 的先监听后扫描与 rescan 要求见[官方指南](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html)。

观察目标是当前 Root、展开目录和必要父目录，不递归扫描整块磁盘。进程共享 scheduler/watch 资源，Window 只持有自己范围内的观察租约；避免一窗口一套完整树索引。

### 4.2 远程

| 能力 | 策略 | 无法省略的处理 |
| --- | --- | --- |
| 有可恢复 change feed | 保存合法游标，消费增量并做针对性校准 | 游标过期/断档后 reset；确认更新提交后再推进 checkpoint |
| 有事件通知但无完整重放保证 | 通知使目录/对象失效，加速 refresh | 去重、乱序、丢消息、重连补扫；通知本身不证明完整 |
| 只有 List/Stat | 可见目录自动轮询，闲置退避，恢复前台/网络后立即校准 | 请求预算、公平调度、完整扫描进度、服务错误与权限状态 |
| 新凭证获取被锁定、凭证过期或权限变化 | 保留已观察内容；无法继续的新操作标注暂停，恢复授权后自动继续 | 不反复弹密码框，不把失败显示为空目录 |

Vault Lock 只阻止后续凭证获取，已发放的 discovery/task 凭证仍按原生命周期继续，不因 Lock 自动撤销。Connection 修改、显式撤销、过期或实际权限拒绝各自执行对应 fence；scheduler 不能将这几种情况合并为一个强制取消规则。

普通 S3/S3-compatible 应默认第三种。AWS S3 的强一致 List 并不提供多页事务快照或通用目录变更游标；S3 event notification 要有额外配置和消费通道，不能要求只有只读凭证的桌面用户必须配置基础设施。通知是至少一次交付、可能乱序；只能将其视为加速信号。资料见[AWS 一致性](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html#ConsistencyModel)、[S3 通知](https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventNotifications.html)和配套同步笔记。兼容 S3 协议不等于具备 AWS 的全部一致性保证。

HDFS inotify 是可选的独立能力，不能从支持 HDFS 列举推导出来。Java NameNode 的权限/编辑日志和所选 Rust client 是否支持都需验证；不为自动刷新要求普通桌面用户使用超级用户权限。现有 HDFS native 路线和每操作 token 政策仍由 [ADR-0210](../decisions/0210-choose-checked-native-hdfs-and-bundled-kerberos.md) / [ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md) 管理；本方案没有改成 WebHDFS、自动部署代理或新增远程权限。

SFTP 和 FTP 的基础列目录协议也没有通用 change feed：由相同协调器执行有界自动扫描，但使用各自 cost model。SFTP 可按 handle 逐批读取；FTP 通常重开目录数据流。取消必须处理实际 channel/数据连接、迟到回复和资源释放，不只丢弃 future。若将来支持 SSH 远端 watcher/agent，其部署、命令执行、权限、重连和日志保证属于独立可选能力，基础 SFTP 不暗中执行 shell。

自动更新只在用户本次激活的观察范围内调度；从设置恢复 Connection/Root 不自动发起 HDFS 登录或 token mint。显式开始观察后，每轮校准是新的有界操作，计入获取凭证、认证、列举、重试和清理成本。现有“恢复本身不联网”的 HDFS 政策不因新增 scheduler 而消失。

可试验的初始策略（**不是测量结果或 SLA**）：本地事件合并 100–250 ms；远程当前可见目录目标 2–5 秒，稳定无变化逐渐退避到 15–30 秒；后台窗口降低频率。一次完整校准超过周期时不重叠启动下一轮。结合 RTT、限流和本 Connection 请求上限自适应；收到 429/503 或 provider retry 指示时退避并加 jitter，避免恢复网络后所有目录同时启动。

这些秒数只适合作为小目录、低成本操作的实验起点，不是所有协议统一配置。HDFS 每操作认证/token、FTP 数据连接/TLS 与完整目录流、SFTP handle/read-ahead 都要计入本轮成本。retry 分类由 Adapter 映射为临时失败、需要认证、服务端信任变化、能力缺失等；后台不能把 host key 变化当网络错误无限重试或自动接受。

### 4.3 必须避免的分页陷阱

- 首段未出现的条目不代表删除；`truncated`、失败、中断、超限均不是完整目录。
- 对一个完成且符合该 Adapter 一致性契约的遍历，可以计算候选差异；无跨页快照保证且期间有并发变更时，疑似消失条目需要定点复查或下一轮确认。不能把 mixed-time listing 标记为原子快照。
- 对已加载页做 Stat 能发现已知对象修改/消失，却不能发现任意位置的新 key。没有 feed 时，最终必须遍历相应枚举范围；仅轮询第一页会永久遗漏后续新增。
- 大目录分片轮转校准，保留已经完成的进度；事件可优先插队，不能让忙目录饿死其他已观察目录。一直发生写入时只承诺持续自动校准，不承诺某时刻取得完整静态快照。
- 元数据相同（size/mtime）不证明内容没变；ETag 是 provider validator，不泛化为内容哈希。浏览指纹用于失效提示，Open 重新取得真实 Revision。

粗略请求模型：每轮目录请求数约为 `Σ ceil(直接子项数 / provider页容量)`，平均请求率再除以轮询周期，另计 marker/Stat/重试。假设一百万直接对象、每页 1,000 条、10 秒整轮扫描，就是每轮约 1,000 次 List、平均约 100 次/秒；当前 Prisena 最大 500 条页时约加倍。此为数学示例，不是性能测试或云价格报价。若要求所有此类目录秒级变化，必须增加可重放通知/服务端索引等能力。

UI 状态至少区分：加载首段、部分可浏览、正在校准、上次完整校准时间、达到容量上限、离线、授权暂停。保留刷新命令可用于诊断，但正常更新和恢复不依赖它。

## 5. 湖仓识别：目录线索、格式验证、当前版本解析三层分工

**第一层：候选发现。** 复用 admitted plugin declaration。已有父目录列举事实优先使用；对可见/选中目录做少量、有预算的 literal marker probes。对象存储目录是 prefix，不能只 HEAD 一个名为 `_delta_log/` 的对象判断目录存在。marker 缓存需随相关目录失效；权限错误、超时、截断不是“不支持”。多个格式命中保留 ambiguous。

**第二层：验证并打开。** Worker 在真实 Open 中验证格式版本、协议特性、metadata 和来源；浏览器不为每行启动 Worker、不重放整份 Delta 日志、不读取所有 manifest/footer。识别结果仅说明候选格式；另行投影当前选定 build/plugin 的可用操作。尚未有 remote source authority 的 Delta/Iceberg 候选不会因此获得远程 Open/Query。

**第三层：当前表身份与版本解析。** 文件系统目录不足以覆盖所有湖仓发现：

- Delta 的普通日志路径可从 `_last_checkpoint` 提供的较近位置及后续提交减少扫描；checkpoint 不是最新提交本身。新版协议的 `catalogManaged` 表还可能有已批准但未发布到普通日志目录的提交，必须咨询管理 Catalog，不能遍历 `_staged_commits` 猜测。依据 [Delta protocol](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#delta-log-entries) / [last checkpoint](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#last-checkpoint-file)。
- Iceberg 的当前 metadata pointer 来自相应 Catalog/表实现；最大的文件名、最新 mtime 和普通 `metadata` 目录都不提供通用的当前版本权威。REST Catalog 的 Load Table 是可选的正确接入方向。依据 [Iceberg metadata/commit spec](https://iceberg.apache.org/spec/#table-metadata)、[REST Catalog protocol](https://iceberg.apache.org/docs/latest/rest-protocol/)。这不授予当前 Prisena 自动选最新 metadata 的能力。

因此预留独立的 **Catalog Adapter seam**：namespace/table enumeration + 当前 metadata reference；存储 Adapter 处理对象/目录 I/O，格式 Adapter 处理表语义。不要把 Catalog 伪装成文件扩展名规则，也不要为了“识别所有湖仓”恢复已归档 V1 格式。未来新增格式依旧走一份 plugin declaration 和其独立验收。

当前 [Delta/Iceberg table plan](../TABLE_FORMAT_PLUGIN_PLAN.md) 与 [Iceberg leaf guide](../../crates/prisena-iceberg/README.md) 明确区分本地 metadata、selected-JSON native 证据、后续 Complete 源实现和未完成验收。此浏览器方案不改变这些状态。

## 6. 高性能文件读取与浏览更新保持协作，但独立计费

列表先交付名称/类型和 provider 已随页返回的事实；size/mtime/validator 未提供就保持 unknown，不为每一项同步追加 HEAD。识别、目录校准、用户点击 Open 分优先级并有公平性：前台明确操作优先，后台识别和轮询不能耗尽同一 Connection 的并发槽。

真正读取仍按现有 Host/Worker 源授权与冻结 Revision：按需 range read、有界并发、必要时合并邻近范围，并将额外读取字节与取消后到达字节真实计入预算。元数据目录缓存与已验证内容缓存分离；若以后引入内容缓存，其 key 必须绑定源身份/Revision/授权和范围，不能按路径复用。列举事件既不能证实某段字节有效，也不能使旧 Session 静默切到最新对象。

这一轮优先优化首屏延迟、请求放大、锁竞争和校准成本；不把“高性能获取文件”解释为后台预下载全部数据。

## 7. 分阶段落地与验收

| 阶段 | 工作 | 完成的可观察结果 |
| --- | --- | --- |
| P0：契约与测量 | 用 native/reducer 成对 fixture 验证 re-list 行为；记录首屏、List/Stat 数、锁等待、队列/内存 | 现有行为基线与失败用例；不靠 Browser Mock 宣称 native 正确 |
| P1：通用观察模型 | Local/S3 Adapter，并与进行中的 HDFS 对齐 namespace/source/授权契约；稳定展示 ID；按目录 epoch/patch/reset；锁外 I/O；有界缓存与取消 | 手动触发校准也不闪空、不重复、不丢选中；旧回复和丢包可恢复；HDFS 不需要扩散 UI 分支 |
| P2：自动更新 | 本地 watcher + reconciliation；S3 自动预算化轮询；唤醒/重连恢复 | 当前观察范围的增删改自动出现；中断能恢复；陈旧状态真实 |
| P3：目录候选识别 | 声明驱动 marker 调度、复用列表事实、负缓存失效和歧义；支持来源能力单独判定 | 湖仓标识准确、有解释；目录遍历不触发重型表解析 |
| P4：更大目录与更多来源 | 有界页回收/索引策略；分步接入 SFTP、FTP/FTPS；评估各 Adapter 实现库、可选 feed/Catalog；HDFS 按其独立 gate 并行推进 | 新存储不改 Explorer；浏览、读者和每项格式操作分别验收 |

P3 的远程 marker 探测及后续远程表 Open/Catalog 会触及现有声明/源权限契约，必须分别设计、记录并验收；不将当前 local-only 声明直接改为 universal。P4 的依赖或不可逆安全政策才需要对应 ADR；本调研不先写接受决定。

必要测试与观测：

- 列举+监听竞态；rename/atomic replace/delete-recreate；overflow、重复/乱序事件、序列缺口；旧 cursor/响应不得进入新目录 epoch。
- 多页中途增加/删除、token 过期、只拿到半页、请求失败、部分 marker 权限不足；不得误删或误判 absent。
- vault lock、Connection 修改/撤销、网络断开/唤醒、关闭 Root/Window；停止新获取和释放任务，同时维持既有已发凭证语义。
- 1k/100k/1M 项目录与有限窗口；多 Window 公平性；慢 RTT、429/503；记录 first-page p50/p95、变化可见 p95、完整校准周期、请求/字节、Host 锁等待、FD 与内存峰值。百万项测试需说明是 synthetic transport、真实本地还是实际云端。
- provisional 目标可设本地普通事件到 UI 的 p95 < 1 秒；远程小目录健康环境在配置周期加单轮耗时内更新；它们是待测目标。大目录用真实校准周期和覆盖声明，不沿用小目录指标。
- Rust 单元测试覆盖状态机与 Adapter 契约，frontend reducer 使用 native 真实 ID/分页模式；新增 wire 走生成流程。实现阶段按仓库矩阵执行自动检查、macOS native smoke、light/dark 与最小窗口，并同步 ARCHITECTURE/PLUGINS/S3 文档。

## 本次核验范围

完成当前代码和合同文档的静态核对，以及配套笔记所列一手文档/源码对比。未运行性能 benchmark、native 自动同步、实际 S3/HDFS 集群测试；所有新 Interface、周期、SLO、缓存和同步能力均为建议。文档验收为本地链接与 `git diff --check`，原有未提交 HDFS 工作保持原样。
