# 多存储文件浏览器的自动同步：开源设计与协议边界

- 状态：调研与设计建议，非规范；未实现、未进行性能或原生验收。
- 调研日期：2026-10-29（Asia/Shanghai）。所有外部来源于该日查阅。
- 范围：文件浏览器的目录发现、缓存收敛和格式识别失效；不包含文件内容复制、远程写入或湖仓事务同步。
- 证据：官方文档、官方仓库源码。`main` / `current` 链接是查阅时版本，不构成依赖 pin。
- 同日补充：[分层架构](storage-browser-layered-architecture-20261029.md)、[SFTP/SSH](storage-browser-sftp-ssh-20261029.md)、[FTP/FTPS](storage-browser-ftp-ftps-20261029.md)。HDFS 是进行中的接入，作为当前架构约束；FTP/SFTP 是本次设计覆盖的后续来源。

## 结论

统一方案应保证“浏览器持续自动更新，断线后自动恢复，用户无需手动刷新”，并按存储能力说明更新延迟。不能把所有存储包装成必然可靠的实时 `watch()`。推荐组合是：**有界目录视图 + 变化信号 + 自动核对 + 明确的新鲜度状态**。

本地事件、远程变化日志和轮询都进入同一个核对协调器。事件帮助缩短延迟，重新读取当前状态负责纠正遗漏、重复、乱序和分页竞态。文件浏览器持续更新，不意味着已经打开的 Inspection Session 或 Query 可以悄悄换到另一份源版本。

## 可以借鉴的项目与事实

| 参考 | 经官方来源核实的做法 | 对 Prisena 的启示 |
| --- | --- | --- |
| VS Code | 文件服务按 URI scheme 将 watch 请求路由到 provider，去重相同/重叠监听；本地 watcher 独立进程运行；消失路径可暂停并重试。 | provider 负责存储差异，原生协调器共享监听与生命周期，React 不维护多个存储刷新循环。 |
| Watchman | 订阅带 clock，可从 `since` 重接；历史不可用时出现 fresh instance；丢失事件后 recrawl。 | 变化游标与列目录游标分开；恢复协议必须包含 reset/reconcile，不能只定义 create/update/delete。 |
| Syncthing | watcher 与周期全量扫描并用，扫描周期带随机扰动；明确建议保留扫描以补漏。 | 借鉴“通知加核对”，不照搬内容哈希、复制和冲突合并。浏览器只需核对元数据和识别依赖。 |
| Microsoft Graph delta | 初次和后续枚举统一在 delta 协议中，分页结束返回 deltaLink；旧 token 可能要求重新枚举。 | 有服务端增量协议时优先使用，避免自己把普通分页误认为一致快照。 |

VS Code 官方说明 SSH/WSL/容器中的 watcher 在目标文件系统侧运行；网络盘及第三方驱动不保证事件，OS 也可能丢事件。因此“VS Code 能远程实时”不能推导成“只要客户端持有远程目录 URL 就有实时通知”。其 wiki 还注明 2024-09 因稳定性问题关闭部分事件关联用法，不宜把该部分的设想称为当前已全面采用的模式。
来源：[watcher internals](https://github.com/microsoft/vscode/wiki/File-Watcher-Internals)、[watcher limitations](https://github.com/microsoft/vscode/wiki/File-Watcher-Issues)。

VS Code 的 `IFileSystemProvider` 暴露 capabilities、文件变化事件、watch、stat、readdir 等；`readdir` 返回完整数组，并不是大目录的服务端 continuation 协议。可借鉴 provider 边界，但 Prisena 应保留自己的有界分页、取消和原生权威。
来源：[官方接口源码](https://github.com/microsoft/vscode/blob/main/src/vs/platform/files/common/files.ts)。

Watchman 建议客户端记住最后的 clock，重连时用它订阅；`is_fresh_instance` 表示旧增量基线不能沿用。其 query 还能用 cookie 等待 watcher 的观察追上请求时点，说明“事件流已建立”和“视图已经同步”是两种状态。cookie 会写文件，Prisena 的只读浏览器不应直接照搬这种实现。
来源：[subscribe](https://facebook.github.io/watchman/docs/cmd/subscribe)、[query](https://facebook.github.io/watchman/docs/cmd/query)。

Watchman 在 Linux 队列溢出后递归扫描以重新同步，macOS 也可能达到事件缓冲上限；其文档同时指出频繁 recrawl 代价高。Prisena 应把异常恢复降格为“相关缓存范围需重新核对”，分预算修复，避免事件风暴造成无限递归扫描。
来源：[Watchman troubleshooting](https://facebook.github.io/watchman/docs/troubleshooting.html)。

Syncthing 默认启用 watcher，同时约每小时全扫描，并将实际间隔随机化到配置值的 3/4–5/4；文档明确表示 watcher 可能漏报。它的默认合并延迟用于内容同步，不是浏览器交互延迟指标，不能原样照搬。
来源：[Understanding Synchronization](https://docs.syncthing.net/users/syncing.html)。

## 存储能力必须分层

| 存储/连接实际能力 | 自动更新方案 | 能够承诺的范围 |
| --- | --- | --- |
| 本地 APFS 等可靠提供事件的文件系统 | FSEvents 等事件触发核对，恢复/异常/低频巡检补漏 | 通常近实时；事件风暴、挂载变化、休眠后自动追赶 |
| 网络挂载文件系统 | 尝试本地事件，但根据实际支持启用轮询补偿 | 自动最终收敛；不能继承本地盘的实时承诺 |
| 有可恢复变化日志的远程服务 | 从 checkpoint 拉增量；可选推送唤醒；日志缺口时重建 | 服务端日志覆盖期间可追赶；需体现日志落后和失效 |
| 已配置 S3 通知的连接 | 消费事件并定点核对，周期重扫补充 | 低延迟提示，不保证顺序或秒级 SLA |
| 仅有 LIST/STAT/READ 的 S3 兼容或其他远程存储 | 预算化、按兴趣范围的自动列举与核对 | 网络可用、预算足够且变更速率可处理时收敛 |
| HDFS 原生连接 | 依据选定客户端和授权确认能力；普通列表轮询是保底 | 有 HDFS 服务不等于拥有可消费 inotify 的客户端与权限 |
| SFTP over SSH | 持有目录 handle，分批读取；无已验收扩展时自动重新枚举 | 断线后 handle 失效，不存在通用跨连接续页或 watch |
| FTP / FTPS | 自动读取 MLSD/LIST 目录流并核对，按完整扫描成本调频 | UI 分页不是服务端 token；读到数据 EOF 后还要处理命令最终结果 |

这一能力表是接口建议，不表示 Prisena 当前已经实现所有连接。HDFS 路线继续遵守现有 [ADR-0210](../decisions/0210-choose-checked-native-hdfs-and-bundled-kerberos.md) 原生受控 Rust/MIT 方案及 [ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md) 逐操作 token 策略。下文 Java/REST 资料仅用于比较协议能力，不建议切换到 WebHDFS 或默认引入高权限服务。

### 本地：先监听，再枚举，扫描期间发生变化必须再核对

Apple 官方要求先开始监听再扫描，以免在两者之间遗漏变化；扫描期间变化的子目录应再次扫描，不能依赖事件时间戳和扫描时间比较。`MustScanSubDirs`、事件丢失以及 root 移动/删除都要求重新扫描相应范围。其事件历史本身被定义为提示信息。
来源：[FSEvents Programming Guide](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html)。

建议的启动流程：

1. 在 Root 权限内建立监听，取得 ready 确认；初始化有界 dirty 集合。
2. 开始列举，分页可先呈现，但保持 `reconciling`，不声称全目录一致。
3. 期间事件仅记录受影响目录/对象并合并；首次页面提交后对 dirty 范围再核对。
4. 提交核对结果时检查 collection epoch 与事件水位。期间再有变化则保留 dirty，再排一次。
5. watcher 溢出或本地 dirty 队列超限时，合并成范围级 reset，作废该范围的增量完整性，再自动重建。

这能消除“list 完成后才 watch”的明显窗口，不构成任意 OS/网络盘上的原子快照保证。若底层事件不可恢复或无法证明追上水位，周期核对仍是必要补偿。长期高频修改的目录应继续显示正在更新，不能无限重试后假称稳定。

### S3：强一致 LIST 解决可见性，不自动提供变化日志

AWS 官方保证成功写入后的 GET/LIST 可见该写入，删除后列表也不再出现该对象。这个保证不能外推到任意 S3 兼容服务。
来源：[Amazon S3 data consistency model](https://docs.aws.amazon.com/AmazonS3/latest/userguide/Welcome.html#ConsistencyModel)。

`ListObjectsV2` 每次最多 1,000 项，支持 prefix、delimiter、continuation。一般桶按 key 排序，directory bucket 不保证该顺序。该 API 没有提供跨整个分页过程的快照版本，也没有“自上次以来变化”的游标；因此普通 continuation 不应当被用作变更 checkpoint，这是基于接口契约的推论。
来源：[ListObjectsV2](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html)。

S3 通知需要配置桶及 SNS/SQS/Lambda/EventBridge 目的地，采用至少一次投递，通常秒级但可能一分钟或更久。普通只读 List/Get 权限并不自动带来这一设施。
来源：[S3 Event Notifications](https://docs.aws.amazon.com/AmazonS3/latest/userguide/EventNotifications.html)。

通知可能乱序；PUT/DELETE 的 sequencer 仅能比较同一 key，不能排列不同 key 的全局事务顺序。建议用它去重/丢弃旧提示，然后按当前对象状态核对，而不是把“最后收到的消息”直接当作事实。
来源：[event message structure](https://docs.aws.amazon.com/AmazonS3/latest/userguide/notification-content-structure.html)。

因此第一阶段不必创建云端通知设施：让已有只读连接自动轮询可见范围即可。通知集成应为显式能力扩展；它涉及额外权限、生命周期和成本，并且不能把一个共享消费队列误当成每个桌面客户端都会收到全部消息的广播。

### HDFS：有 inotify API，不代表所选客户端或普通用户可用

官方 `DFSInotifyEventInputStream` 提供按事件批次读取，落后过多导致日志删除时抛 `MissingEventsException`，并提供落后 txid 估计。它是恢复协议的重要参考；缺口之后继续读取不等于已经补齐缺失事件，浏览器仍需重新核对。
来源：[Hadoop 3.5.0 Java API](https://hadoop.apache.org/docs/current/api/org/apache/hadoop/hdfs/DFSInotifyEventInputStream.html)。

Hadoop 3.4.2 `NameNodeRpcServer.getEditsFromTxid` 明确调用 `checkSuperuserPrivilege`。该源码事实不能当作将所有版本/部署一概判定的理由，但足以否定“默认给普通只读浏览器启用 inotify”的假设。若未来实现事件中继，必须另外确定最小权限、范围过滤与安全边界。
来源：[Hadoop 3.4.2 NameNodeRpcServer](https://raw.githubusercontent.com/apache/hadoop/rel/release-3.4.2/hadoop-hdfs-project/hadoop-hdfs/src/main/java/org/apache/hadoop/hdfs/server/namenode/NameNodeRpcServer.java)。

官方 WebHDFS 3.5.0 有 `LISTSTATUS_BATCH`，其操作清单未提供 inotify。此对比说明列表分页与变化日志属于独立能力，而非建议采用 WebHDFS。
来源：[WebHDFS REST API](https://hadoop.apache.org/docs/current/hadoop-project-dist/hadoop-hdfs/WebHDFS.html#Iteratively_List_a_Directory)。

### 服务端增量协议：不要把不同 token 混在一起

Graph delta 用 nextLink 拉完当前枚举，用 deltaLink 追踪后续变化；旧 token 返回 410 时需重新枚举。同一项可能出现多次，以最后一次为准，并用稳定 id 跟踪。官方明确说，发生并发写入时，普通 children 分页不能代替 delta 的完整初始同步。
来源：[driveItem delta](https://learn.microsoft.com/en-us/graph/api/driveitem-delta?view=graph-rest-1.0)。

Google Drive 的 changes 集合也提供 startPageToken 与 changes.list，返回发生变化文件的当前状态。可作为“checkpoint + current-state reconciliation”的另一个参考。
来源：[Retrieve changes](https://developers.google.com/workspace/drive/api/guides/manage-changes)。

## 建议的统一同步契约

以下均为设计建议，不是现有 Rust/IPC 类型：

```text
Storage capabilities
  listing: paged | bounded-complete
  ordering: source-defined | lexicographic
  changes: none | invalidation-events | resumable-feed
  revision: provider-specific observation

Directory view
  entries + listing cursor + collection epoch
  coverage: partial | complete-for-enumeration
  freshness: checking | observed | stale | offline | needs-attention
  lastSuccessfulCheck + scope + feed lag / retry state

Change batch
  scope + epoch + sequence
  affected entries / affected directory / reset required
  optional provider checkpoint (native only)
```

`observed` 表示某个范围最近成功观察过；不表示远程源已冻结或全部目录持续保持最新。UI 应展示“刚检查 / 正在同步 / 离线，上次检查……”，不要把一个页面请求成功后的时间写成“整个 Root 已同步”。权限或凭证确需用户操作时展示需要处理的原因；正常暂时错误由后台自动重试。

协调器拥有四件事：兴趣范围、任务调度、cache/Entry 合并、变化投影。Provider 只实现实际存储能力与安全 I/O，格式插件只声明/执行有界识别。由一个统一 reducer 投影每批变化，保留展开、选择、焦点与滚动位置。

这里的 `listing` 还须细分为服务端 token、连接内 handle、不可续传流、受限完整结果；不能由同一个 UI cursor 推导相同恢复能力。UI 的更新 sequence、provider 目录 continuation 和 change feed checkpoint 是三种不同的值。SFTP/FTP 的具体协议依据见上述专项笔记。

### 分页与删除是最容易出错的边界

- 同一目录至多一个核对/续页写入者；新 epoch 作废旧 cursor，迟到结果不回写。
- 旧缓存中的项目没出现在新第一页，不能推断已删除；也不能把目录达到保留上限当作全量核对结束。
- 真正删除需要对象级可信不存在结果，或已覆盖目标范围的完整列举核对；鉴权失败、超时、部分响应都不构成删除证据。
- S3 等没有快照的分页过程中可发生插入/删除；重复页面需去重，早于 continuation 的新增对象依赖下一轮从头核对发现。
- 无变化日志的大目录，持续 churn 可能使有限扫描不断落后。因此同步目标必须绑定可见/保留范围、预算和收敛前提。百万对象目录无法同时承诺低请求量、全量秒级新鲜与无需服务端索引。
- 部分可见视图允许低延迟更新已知对象；若只核对 retained entries，则不能宣称已经发现所有新增项。需要独立的公平分页扫描来发现新对象。

### 自动调度与资源预算

优先级建议：当前可见目录与刚激活条目 → 展开目录 → 保留但不可见目录 → 后台巡检。每连接共享调度器，避免多个窗口对相同目录重复扫描；原生 Window/Root 的结果权限继续隔离。共享只适用于完全相同的 authority/connection revision，不能跨凭证或 scope 合并。

共享观察计划/元数据不等于共享已认证连接。HDFS 的每操作 token 政策照常执行；SSH/FTP 是否能复用连接由认证生命周期、endpoint trust 和取消隔离决定，不能按 hostname 默认建立全局池。恢复持久化配置本身不触发 HDFS 登录；用户激活本次观察后，才对其范围调度新的有界操作。完整成本还包括认证、派生连接、清理和握手，不仅是 List 调用次数。

轮询间隔按变化频率与活跃度调整，并加 jitter；上限、吞吐和公平性由显式策略控制。可以先试验“活跃可见目录数秒级、展开未见目录数十秒级、冷范围分钟级”的目标，但这些是待测假设，不能写成验收数字。前台 Open/Query 需要保留 I/O 配额。

粗略 LIST 请求率可以用 `Σ(每范围每轮页数 / 轮询间隔)` 估算。例如 20 个可见目录、每目录只需 1 页、10 秒一轮，就已经约 2 次 LIST/秒、7,200 次/小时；若每目录需要 100 页，同频率会变成 200 次/秒。该算式是容量示例，不是成本报价或产品配置。

缓存容量、watcher 数、dirty 集合、并发、请求/字节速率、后台页面预算和队列等待时间都需要上限。dirty 集合溢出应折叠为范围级 reset，不能继续为每个路径排独立任务。变化事件不应触发无界并发或把整个 Root 每次全部重扫。

断网时保留已显示行并标记 stale；指数退避并带 jitter；恢复网络、应用回到前台、系统唤醒、凭证恢复时提高当前兴趣范围优先级。sleep/reconnect 后尝试恢复 checkpoint；游标失效或历史缺口则自动重建。不能只重新连接事件流而保留“已同步”状态。

### 识别同步与内容同步的边界

为识别结果保存其依赖：被探测文件版本、目录标记或元数据路径。只使相关结果失效，避免任意文件变化都递归重跑所有插件。识别结果可以从 candidate 回到 checking/unavailable；失败不能被记成永久“不支持”。

目录标记出现并不等于湖仓提交完整；变化通知也不提供事务原子性。应在短暂合并窗口后由插件重新执行有界探测，Open 仍使用当前权威重新捕获并验证。已打开 Session 的证据与源 revision 保持不变；可提示存在更新并另行重开，不能由浏览器同步直接改写。

## 验证建议

1. 在初始列举每个 await 边界注入 create/delete/rename，证明无“list 后才 watch”的窗口；验证持续变化时不伪造完成状态。
2. 注入重复、乱序、延迟、断流、overflow、checkpoint 失效与 IPC sequence 缺口，证明自动进入 reconcile/reset 并恢复。
3. 在分页边界插入排序更早的新 key；旧项目未落在第一页；超过缓存上限；持续 churn。确保不误删、不永远卡在旧 continuation、不声称全量同步。
4. 多窗口、Root 替换、连接编辑、权限撤销与凭证锁定时，验证没有越权共享、迟到回写或新增凭证获取越过既定 vault 语义。
5. APFS 测量事件到可见行的延迟；远程测量发现延迟、LIST/STAT 请求率、字节、队列公平性与前台任务受影响程度。把服务延迟与客户端开销分别记录。
6. 休眠/唤醒、离线/恢复、目录消失/重建和大批原子替换中，检查选择、展开、焦点、滚动保持及最后检查范围的真实性。

这里只建议后续测试与原生验收范围；没有以浏览器 mock 或文档调研替代已实现行为的验收。
