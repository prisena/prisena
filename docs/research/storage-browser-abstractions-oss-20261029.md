# 多存储浏览器的开源抽象、列举与同步设计调研

日期：2026-10-29。状态：设计调研与建议，不是依赖采用决定，也不授予新的存储、凭据或湖仓读取权限。本文只记录读取官方文档与源码的结果，未运行这些项目的性能测试。

## 结论

建议由 Prisena 拥有浏览目录、分页会话、缓存和同步协调的契约，底层按能力复用存储库。`object_store` 或 OpenDAL 能统一存储操作，但都不能直接提供完整的“可见目录持续更新”产品能力。借鉴 rclone 的可选能力和失效机制、VS Code 的订阅生命周期，比把所有存储强行包装为 POSIX 文件系统更合适。

“无需手动刷新”应定义为：活跃浏览范围自动观察、自动重试、自动恢复，并明确显示最后成功同步时间和暂时落后状态。它不等价于任意后端、任意规模、断网期间也能保证实时一致。下面的事实和建议分别列出。

## 已核实的开源设计

| 项目 | 可借鉴的设计 | 不能直接照搬的部分 |
| --- | --- | --- |
| Apache OpenDAL | 能力声明；流式列举；显式补取元数据；条件读和版本读 | `list` 会全量物化；库提供的分页选项不自动成为浏览器的内存预算；所查公共操作契约没有通用目录 watch/changefeed |
| Apache Arrow Rust `object_store` | Rust/DataFusion 生态中的对象元数据、范围读、条件读；对象存储原生分页 | 通用 `ObjectStore` 与可选 `PaginatedListStore` 是两种契约；前者的非递归 `list_with_delimiter` 返回完整 `ListResult`；不提供浏览目录订阅 |
| rclone | 后端可选 `ChangeNotify`、`ListR`、`ListP`；目录缓存失效；远端能力不齐时保持真实语义 | `poll-interval` 不是对所有远端自动补齐轮询；全树预列举可能占大量内存；文件挂载缓存与目录视图缓存有不同目标 |
| VS Code | 资源 URI → provider 路由；`watch` 返回可释放订阅；按范围去重与恢复 watch | 扩展 API 的 `readDirectory` 返回整个目录数组、`readFile` 读整个文件，不宜作为大数据浏览器的 I/O 契约 |
| KDE KIO / KCoreDirLister | 协议 Worker 分批报告条目；独立目录模块维护缓存并发出增删改信号 | KIO Worker 不等于 Prisena 格式 Worker；官方自动更新说明只保证其本地 KDirWatch 路径 |
| Apache Commons VFS | scheme/provider、能力枚举、独立文件监控 | `getChildren` 全数组；默认 monitor 是轮询，不能从统一事件接口推导远程实时 |
| fsspec | 独立目录缓存、TTL/LRU、显式失效和分批并发 | TTL 不是主动同步；实例/内容缓存默认策略不能代替 Prisena 授权生命周期 |
| GIO | 枚举与目录 monitor 分开的接口，统一取消 | monitor 可不受支持，跨后端统一入口不承诺统一能力 |

表中事实的具体来源与边界如下。

### OpenDAL：统一操作，但必须保留成本和能力差异

所查源码将 `Operator::list` 实现为完整收集，而 `lister` 返回流；`limit`、`start_after` 的能力需要由后端声明。其 `Capability` 分别描述列举、版本选择、条件 stat/read 等操作。不要把有方法名误当作所有后端都有同一原生保证。[Operator 源码](https://github.com/apache/opendal/blob/451bc73c1f53b421b9e04685fc77f11e444a00a6/core/core/src/types/operator/operator.rs)、[Capability 源码](https://github.com/apache/opendal/blob/451bc73c1f53b421b9e04685fc77f11e444a00a6/core/core/src/types/capability.rs)

`FutureLister::limit` 明确限制的是底层单次请求返回数量，不是整次列举的总条目数。因此上层仍需自己的总预算、取消和 backpressure。[列举 future 源码](https://github.com/apache/opendal/blob/451bc73c1f53b421b9e04685fc77f11e444a00a6/core/core/src/types/operator/operator_futures.rs#L1465-L1474)

旧 `metakey` 方案会在列举中隐式发起额外 stat。后来的 RFC-5314 以这一性能陷阱为理由提出移除它，并要求调用者显式补取元数据。因此不应把仍能搜到的旧 `list_with().metakey(...).concurrent(...)` RFC 当作当前推荐接口。这里采用其设计教训，不假设 RFC 中每个类型名都与当前实现一致。[Remove metakey RFC](https://opendal.apache.org/docs/rust/opendal_core/docs/rfcs/rfc_5314_remove_metakey/index.html)

当前读取的 `Metadata` 中，文件长度与类型有明确表示，而 `last_modified`、`etag`、`version` 等字段可缺失。浏览器需保留“未知”状态，不能为补齐一列而无条件对每个条目发 HEAD/stat。[Metadata 源码](https://github.com/apache/opendal/blob/451bc73c1f53b421b9e04685fc77f11e444a00a6/core/core/src/types/metadata.rs)

### object_store：项目已锁定的版本已有低层分页

Prisena 的 [Cargo.lock](../../Cargo.lock) 当前锁定 `object_store 0.13.2`。该版本的 `ObjectStore::list` 是递归异步流，结果顺序不保证；`list_with_delimiter` 是非递归目录式列举，返回 `ListResult`。所查 trait 没有 watch 方法。[0.13.2 ObjectStore](https://docs.rs/object_store/0.13.2/object_store/trait.ObjectStore.html)

同一版本还提供独立的 `PaginatedListStore`，文档列出的实现是 S3、Azure、GCS；它适用于无状态分页，而 `LocalFileSystem` 走覆盖范围更广的普通 list。参数包括 `delimiter`、`max_keys`、`page_token`，改变 prefix/options 后重用 token 的行为由实现决定，且不保证结果顺序。这要求上层把 cursor 绑定到目录、过滤条件、连接配置和列举代次。[0.13.2 PaginatedListStore](https://docs.rs/object_store/0.13.2/object_store/list/trait.PaginatedListStore.html)、[0.13.2 分页源码](https://github.com/apache/arrow-rs-object-store/blob/v0.13.2/src/list.rs)

`ObjectMeta` 携带路径、修改时间、大小以及可选 ETag/version；`GetOptions` 能传范围、特定版本和 If-Match 等条件。建议浏览展示使用已有元数据，真正打开对象时再建立带版本约束的读取。ETag 应作为不透明 validator，不假设它一定是内容哈希。[ObjectMeta](https://docs.rs/object_store/0.13.2/object_store/struct.ObjectMeta.html)、[GetOptions](https://docs.rs/object_store/0.13.2/object_store/struct.GetOptions.html)

### rclone：同步能力是可选接口，不是统一开关

`ChangeNotify` 是可选接口，其回调报告变化路径；轮询实现须服从传入 interval，零值暂停，关闭 channel 后释放资源。VFS 只有在后端提供该接口时才启动它，否则记录不支持 `poll-interval`。所查源码也提供按批回调的非递归 `ListP` 和递归 `ListR`；`ListR` 只应在比逐目录遍历更有效时实现。[Features 源码](https://github.com/rclone/rclone/blob/1053463755dea408a4abd42bf2ce917a3884a62a/fs/features.go)、[VFS 初始化](https://github.com/rclone/rclone/blob/1053463755dea408a4abd42bf2ce917a3884a62a/vfs/vfs.go)

VFS 文档区分目录缓存与文件内容缓存：支持 polling 的后端能按轮询间隔发现外部修改；不支持时，要等目录缓存过期后再读到变化。`changeNotify` 的实现主要使相关目录缓存失效，而不是把每个通知当成完整且可靠的新目录状态。[VFS 目录缓存](https://rclone.org/commands/rclone_mount/#vfs-directory-cache)、[失效实现](https://github.com/rclone/rclone/blob/1053463755dea408a4abd42bf2ce917a3884a62a/vfs/dir.go#L277-L291)

`--fast-list` 用更多内存换较少 API 事务。它是全树同步场景的成本选择，不应成为交互浏览默认；官方 S3 文档给出的量级是百万条目约 1 GiB，属于 rclone 的经验值，不能作为 Prisena 内存模型。浏览器更应优先当前层级与当前可见范围。[rclone 列举策略](https://rclone.org/docs/#fast-list)、[rclone S3 成本说明](https://rclone.org/s3/#avoiding-get-requests-to-read-directory-listings)

### VS Code：学习生命周期，不照搬全量 I/O 形状

官方 API 使用 URI scheme 路由文件 provider，`watch` 支持递归/排除规则并返回 `Disposable`，变化以创建、修改、删除事件发出。但 `readDirectory` 的返回值是完整名称/类型数组，`readFile` 也是整个文件。前者的生命周期值得复用，后者不适合海量对象目录与有界随机读取。[FileSystemProvider API](https://code.visualstudio.com/api/references/vscode-api#FileSystemProvider)

官方 watcher 说明记录了相同订阅去重、重叠递归 watch 合并、复用 watcher，以及目录被删除后暂停、重新出现后恢复的设计。该 Wiki 也明确注明部分事件关联方案未启用；不能把其中计划项宣传为已部署能力。这里只借鉴去重、共享和恢复机制。[File Watcher Internals](https://github.com/microsoft/vscode/wiki/File-Watcher-Internals)

### KDE KIO：协议操作与持续目录投影是两个模块

`WorkerBase::listDir` 实现协议列举，调用 `listEntries` 分批交付；`KCoreDirLister` 独立于图形展示，维护目录条目，向调用者提供 `itemsAdded`、`itemsDeleted`、`refreshItems`、取消/完成等信号。`updateDirectory` 对缓存计算变化；其文档明确自动触发对应本地 `KDirWatch`。这与 Prisena 所需的“protocol Adapter → 有状态目录观察 → Explorer”最接近，也说明仅有 protocol worker 不够。其批量回调本身不证明有总内存界限、可恢复分页或所有远程自动更新。[WorkerBase](https://api.kde.org/kio-workerbase.html)、[KCoreDirLister](https://api.kde.org/kcoredirlister.html)

KIO 的 Worker 是协议 I/O 执行机制；Prisena 的现有 Worker 是隔离的格式执行/源读取进程。借鉴模块分工不意味着直接给 Host 加 DataNode/body read，或把所有格式 Worker 改成协议守护进程。

### Apache Commons VFS：能力与监控应独立于通用文件对象

`FileSystemManager` 根据 scheme 选择 provider，也能查询 provider capabilities；文件通过 `FileObject` 表示。其基础示例 `getChildren()` 返回完整数组。`DefaultFileMonitor` 则是独立的轮询实现：检查前清理缓存，再比较存在性与修改时间。因此“统一文件 Interface”和“自动更新机制”是可分开的职责；轮询也不能把弱修改时间提升为不可变版本。[使用指南](https://commons.apache.org/proper/commons-vfs/api.html)、[FileSystemManager](https://commons.apache.org/proper/commons-vfs/commons-vfs2/apidocs/org/apache/commons/vfs2/FileSystemManager.html)、[DefaultFileMonitor](https://commons.apache.org/proper/commons-vfs/commons-vfs2/apidocs/org/apache/commons/vfs2/impl/DefaultFileMonitor.html)

### fsspec / GIO：缓存、并发、watch 各自有契约

fsspec 的 directory cache 有 TTL、LRU 上限及显式 `invalidate_cache`；外部写入频繁时可关闭缓存。部分异步操作按批调度，以免耗尽 FD/内存。这些都是可借鉴的内部机制；缓存过期后“下次访问再读取”本身不会让一个一直显示的 Explorer 自动更新。URL chaining 和全文件缓存也只是它的可选模式，不成为 Prisena 自动下载、跨来源授权或凭证实例复用的理由。[缓存特性](https://filesystem-spec.readthedocs.io/en/latest/features.html#listings-caching)、[异步批处理](https://filesystem-spec.readthedocs.io/en/latest/async.html#coroutine-batching)

GIO 的 `monitor_directory` 明确允许因底层不支持监控而失败，并单独提供取消。它印证了 capability 必须是可选、可协商的，不能因为 File Interface 有一个 monitor 方法就宣称所有 URI 都支持实时更新。[GIO monitor_directory](https://gnome.pages.gitlab.gnome.org/gtk/gio/method.File.monitor_directory.html)

这些新增来源于 2026-10-29 查阅；Commons VFS API 页面标注 snapshot，KIO/GIO/fsspec 为当日在线文档。它们是架构证据，不构成库版本采用建议。FTP/SFTP 的具体协议约束见 [FTP/FTPS](storage-browser-ftp-ftps-20261029.md) 与 [SFTP/SSH](storage-browser-sftp-ssh-20261029.md) 专项笔记。

## 对 Prisena 的具体建议（尚未实现）

### 1. 自有薄契约，允许底层不统一

建议分成三组接口，名称只是讨论用语，不是已决定的公共 API：

- **存储访问**：`stat`、`read_range`、列举流/原生分页、资源身份与 capability。连接持有原生配置和授权引用，WebView 只使用不含秘密的标识。
- **目录观察**：订阅指定目录、获取首批与后续窗口、取消、同步状态、目录变更批次。由一个 native 协调器拥有缓存、共享请求与重试。
- **格式识别**：接收列举线索与受预算约束的探测能力，产生候选、非目标、歧义、探测失败等状态。真正的格式验证属于 Open；候选识别不直接授予读取权限。

`StorageRef + provider-native locator` 应保留后端原生身份。展示名称、对象 key、目录分隔、大小写、符号链接与目录对象不是同一个概念；不要先把一切变为本地 `PathBuf` 再尝试还原。

建议声明的能力至少包含：目录是真实体还是 prefix；列举是流、续传 token 还是全量；排序保证；list 已含哪些元数据；条件读取与 immutable version；watch/changefeed 的范围、恢复 token、重复/丢失语义；以及代价提示。未知能力应显式表示。

### 2. 分页是浏览会话的职责，排序与同步要一起设计

有原生 token 时直接封装；只有流时保留有界列举会话；只有全量 API 的后端则如实标明限制，并考虑受限磁盘索引或超限结果，不能借“分页”把全量物化藏起来。

UI cursor 不直接等于后端 token：它还要绑定连接身份、路径、排序/过滤参数和 generation。换目录、配置变化或重建索引时使旧 cursor 失效。结果窗口有最大条目数与字节数，读取队列和增量事件队列也各有上限。

任意字段全局排序需要完整索引或后端排序能力。只取得一部分时，应显示“已加载范围排序/正在索引”等真实状态，不能给出完整全局排序的假象。虚拟列表解决 DOM 数量，不解决 native 全量缓存、序列化或 WebView 状态占用。

对没有快照保证的后端，多页列举只能称为“某次观察过程”。删除条目不能依据失败、截断或未完成的一轮扫描推断。建议每轮扫描有 generation，只有成功完成覆盖后才能执行该范围的缺失删除；扫描期间收到的 invalidation 要重新验证相关范围。

### 3. 自动同步的共同核心是 reconciliation

本地 watch、远端 changefeed、服务端通知、轮询都应接入同一个状态机：

`事件或定时到达 → 标记受影响范围失效 → 合并/去抖 → 预算内重列举或 stat → 对比已知视图 → 发布有序增量`。

事件是加速失效的线索；目录视图来自已成功读取的证据。watch 溢出、feed token 过期、睡眠恢复和网络重连都进入重新核对流程。只收到“父目录变了”也可正确恢复，避免把底层各异事件强行变成精确 rename。

活跃目录共享一个订阅与请求队列，多窗口按引用计数复用；当前目录最高优先级，展开祖先和收藏次之，未浏览的树默认不全量监控。没有变更 feed 的后端由协调器执行自适应、带抖动和退避的目录轮询；恢复焦点与网络恢复触发一次核对，不要求用户按刷新。

轮询只能给出有预算的收敛目标。若活跃范围共有 `N` 条目、每页 `P` 条目、预算为每秒 `R` 次 list，单轮列举理论下界约为 `ceil(N/P)/R` 秒，尚未包含网络时延、重试和识别请求。这是设计估算；超大目录要求高频完整检查时，需要后端 changefeed、服务端索引或降低目标，不能仅靠前端计时器解决。

### 4. 三种新鲜度必须分离

建议独立保存：目录视图最近成功核对时间、格式识别依赖的证据版本、已打开 Inspection/Query 的 source revision。目录自动更新可以使旧识别缓存失效，也可以显示已打开来源发生变化，但不能在后台偷偷把运行中的来源换成新版本。

浏览列表只先展示 name/type 和列举自然返回的属性；可见条目、用户选中项和必要的格式标识探测才消耗 stat/range 请求。识别缓存使用 `(storage identity, locator, relevant revision, recognizer version)`，有界负缓存也需要失效。湖仓的 commit/catalog pointer 与目录显示状态应分别建模。

### 5. 选库建议与验证方向

针对对象存储，可先用已锁定的 `object_store 0.13.2` 验证分页与条件读取路径；本地浏览与 watch 使用专门适配器。HDFS 进行中的受控 native client 同期验证通用 Interface，而非等待对象存储抽象完成后再处理。FTP/SFTP 可使用专用客户端或 OpenDAL Adapter，是否采用取决于协议会话、凭据注入、取消、字节计费与现有 source authority 能否保真，而不是支持的协议数量。通用层不要求所有协议选同一个库。

不建议为了浏览器自动同步立即引入 rclone 挂载：挂载缓存无法代替 Prisena 的 revision、预算与 source admission；这里主要借鉴其 capability、目录失效和成本模型。

后续原型应记录首批可见延迟、list/stat/range 请求数、native/WebView 峰值内存、取消后残留请求、事件洪峰丢失恢复、删除与重建、目录跨页变化、离线重连、凭据失效，以及格式探测命中率。首批延迟与最终完整性必须分别测量。本文没有为这些指标给出已验证数值。

## 来源冻结与检查

- 检索日：2026-10-29；OpenDAL 在线文档的不同页面显示不同 0.59.x 版本，故当前源码结论固定到 `451bc73c1f53b421b9e04685fc77f11e444a00a6`（提交时间 2026-10-28）。
- rclone 源码固定到 `1053463755dea408a4abd42bf2ce917a3884a62a`（提交时间 2026-10-28）；网站说明为检索日版本。
- `object_store` 使用与 Prisena lock 相同的 `0.13.2` 文档与 `v0.13.2` 标签，不使用 `latest` 的新 API 推导现有能力。
- VS Code 使用官方 API 与官方 Wiki；Wiki 自述最后编辑于 2024-09-17，作为设计参考而非当前完整源码审计。
- 本次只新增研究文档；未更改依赖、生产代码、凭据、原生接受状态或既有未提交工作。
