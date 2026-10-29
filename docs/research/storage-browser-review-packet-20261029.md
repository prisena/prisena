# 多存储浏览器设计：外部架构 Review Packet

日期：2026-10-29。用途：供独立模型审阅当前设计，随后由主评审人核查与整合。本文自包含；不要求读取仓库才能作答。**仅评审，不修改文件、不执行命令、不登录服务、不部署、不提交代码。** 如有本地只读工具，可核对文末资料；没有工具时只基于本文推理，明确未核验处。请勿把本文建议当成已实现的事实，也勿以外部模型意见替代应用验收。

## 1. 评审任务与输出要求

请作为熟悉桌面文件浏览器、分布式存储、协议实现和 Rust 资源生命周期的架构审阅者，找出下面方案的实际缺口，提出一套更小、更完整、能逐步落地的设计。请使用当前界面可用的最高推理强度，但只输出结论、证据和必要论证，无须披露内部思考过程。

用户要求：支持 Local、已有 S3、正在推进的原生 HDFS，未来包括 FTP/FTPS、SFTP over SSH，之后仍可增加其他方式；高性能获取目录和按需文件数据；识别湖仓格式；本地及时自动更新，远程正常使用无需手动刷新。这里“同步”只指浏览投影跟随外部变化，不是复制文件、双向同步、远程写入或湖仓事务复制。

请输出：

1. 总体判断：可落地、需关键修订或不建议，并说明决定性理由。
2. 按 P0/P1/P2 列问题。每条包含触发序列、被破坏的不变量、影响、具体修复、修复代价及最小验证方法。P0 为越权/错误读取授权/数据完整性根本破坏，P1 为错误同步/资源失控/核心能力不可用，P2 为可维护性或体验问题。不要把所有未定细节都判为 P0。
3. 推荐层次与最小接口；至少给出一次观察、继续浏览、目录删除确认、断线恢复和取消结算的状态转换。
4. 对第 8 节的未决选择逐项推荐方案、备选方案和选择条件；指出不能由客户端承诺的保证。
5. 建议的落地顺序、可验证的完成标准、最先需要做的两个有限原型。区分设计正确性、协议库证明、原生应用验收和性能测试。

请区分“文中已有措施”“措施尚不充分”“新增建议”。反对复杂度时指出可删除的具体层或状态及替代方案。协议或项目事实若需外部核实，给官方资料或精确源码来源；不能访问时标记待核验，不虚构测试、版本和引用。

## 2. 已有实现与硬约束

Prisena 是 macOS 数据工程桌面应用，Tauri/React 前端，engine-free Host 管理连接、权限、发现，隔离 Worker 执行格式插件、源读取和 Query。格式由通用 plugin declaration 注册，不能增加 `ParquetSftp`、`DeltaFtp` 等来源×格式组合插件。跨 WebView/private IPC 类型须 Rust 定义并生成，秘密只经 native 输入和授权 IPC，不进入 WebView DTO。

原调研代码基线为 `d9c769852e4cfeb85a9fc008fbd527280a70ee67`；HDFS 有并行工作。本次没有改应用代码、依赖或既有 ADR。以下是该基线事实，后续实施须重新核对工作区：

- Root 是目录发现对象，关闭/刷新 Root 不关闭已打开的 Inspection Session/Tab。Session、Query、Run 的来源及证据有独立生命周期。
- `workspace_root.rs` 的 `RootSource` 直接分 Local 与 S3 Remote；list/recognize 在 Root mutex 内执行，慢远程 I/O 会阻塞同 Root 操作。
- 默认页 100，最大 500；本地持有 `ReadDir`，S3 持有 continuation token。本地每目录扫描上限 10,000、保留 5,000；每 Root 至多 256 目录、20,000 条目和 1,024 cursor。这是截断式发现，不是任意大目录可达性保证。
- fresh listing 会删除旧子树/cursor并重发条目 ID。前端已有虚拟列表、键盘导航、展开和滚动保留；不能把现有刷新直接放进定时器而宣称持续同步。
- 本地识别消费已准入声明的扩展名、有限 magic/目录 marker；远程目前只按扩展名，目录为 `NotTarget`。没有已实现的远程湖仓识别或目录持续 watcher/scheduler。
- S3 目录条目目前未保留列表天然返回的 size/mtime/ETag；其 discovery 8 MiB 响应限制发生在读完整 body 后，不是分配前硬上限，新同步路径不能沿用为安全模板。

凭证硬约束：ADR-0152 使用用户控制的 SQLCipher vault；现有来源为 vault-static/anonymous，旧环境、Keychain、profile 等自动来源已退役。Vault Lock 只阻止后续获取，不追溯召回已发放凭证。Connection 编辑、显式撤销、expiry、owner release、普通网络失败有不同语义，不能合并成一种“取消”。配置恢复不自动授权新网络访问。

HDFS 硬约束：ADR-0210 选择受检查的原生 Rust NameNode/DataNode 路线和应用交付 MIT cohort，初期范围是 macOS Apple Silicon、精确 Hadoop 3.5.0、单 NameNode、普通 replicated standalone Parquet。精确依赖采用、算法、source 与 native 验收仍有独立 gates。不是 WebHDFS、CLI、整文件下载 fallback，也不是新的格式插件。

ADR-0213 要求每个 Host discovery/check Access Lease 操作和每个 reading Job，从原 Binding 重新取得授权；无 Session token、无跨操作 credential cache。Host 持有 keytab/TGT、强认证并 mint/renew，Worker 只接收有界 typed token 与冻结有效期，不能接收 keytab/TGT或静默转回 Kerberos。Host 无 DataNode 文件读取职责。Generation 不续期；过期阻止后续派发/retry及需有效 Generation 的 cache 使用，已派发请求仍遵守原完成规则。实际 stop/drain 后有限 best-effort token cancel，不宣称立即撤销远端全部残留权限。当前通用设计必须适应这些政策；不替并行 HDFS 工作选择新政策。

## 3. 提议的分层与双路径

提议由 Prisena 拥有 `StorageBrowser`，外部只表达观察目录、推进窗口、释放兴趣。内部集中身份、覆盖、缓存、增量、恢复和预算，协议 Adapter 保留原生差异。

```text
Explorer / Workbench
  ├─ Host StorageBrowser：Observation、Projection、Reconciliation、Scheduler
  │    ├─ NamespacePort：有界直接子项枚举、有限元数据 probe
  │    ├─ 可选 ChangeSourcePort：失效通知或可重放日志
  │    └─ Local / S3 / HDFS / SFTP / FTP 协议 Adapter
  └─ 显式 Open → Host Source Admission → Worker Qualified Source Reader
                                      → Format Plugin → Session / Query

独立 Catalog：逻辑表身份和当前 metadata 指针 → Source Admission
横向约束：Connection/Binding、Endpoint Trust、Operation Authority、资源预算
```

这些是职责，不要求六层 public trait 或每协议完全同栈。可以先在 core 内用私有 module/enum。Host Namespace 不提供通用远程 `read(path)`，也不能转成 Worker reader；共享非秘密类型不等于共享已认证 client。现有本地有限 magic 许可不扩展成 HDFS DataNode/其他远程 body probe。

内部 registry 将已编入、已采用的 AdapterId 关联到 typed config 和 namespace/source factory，配置按 S3/HDFS/SFTP/FTPS tagged union 表达专属字段。BrowseQualification 和 SourceQualification 分开。不引入任意动态加载，不复用格式 `plugin.json` 充当存储插件，不让 UI 穷举协议私有命令。OpenDAL、object_store、专用库只是 Adapter 内实现候选，不拥有产品权限和身份。

讨论用接口：

```text
StorageBrowser.observe(owner, {existingLease?, authorizedDirectoryRef,
  interest, boundedProjection, resumeCheckpoint?, freshnessDemand}) → lease
StorageBrowser.advance(owner, lease, opaqueViewCursor) → bounded progress
StorageBrowser.release(owner, lease) → release that owner's interest

NamespacePort.begin(operationAuthority, admittedScope, limits) → ListSession
NamespacePort.probe(operationAuthority, scope, boundedMetadataProbes)
ListSession.next(pageDemand) / request_stop() / drain() → settlement
ChangeSourcePort.subscribe(operationAuthority, scope, checkpoint?)

BrowserEvent = Snapshot(epoch, sequence, boundedWindow, coverage)
 | Delta(epoch, baseSequence, sequence, boundedPatch)
 | ResetRequired(reason) | Status(freshness, progress, issue)
```

观察租约是长期兴趣，不是长期凭证租约。`advance` 不接收任意绝对路径或更换 Binding。最后一个合法观察者释放后停止共享工作并实际 drain，但不能取消其他 owner 的独立任务。跨 owner 的网络操作合并默认禁用；若以后允许，须证明同一操作所有权、所有消费者各自授权且不延长凭证生命期。合法非秘密缓存共享也须当前 owner/revocation 检查，不能转交别人的 opaque reference。

## 4. 必须保留的能力差异

能力至少分成：ListingMode（原生 token / 连接内 handle / 不可续传流 / 有界完整结果）、重连能否续传、ListingOrder、ListingConsistency（快照 / 遍历观察 / 未知）、元数据字段与精度、ChangeMode（无 / 失效 / 可重放）、ReadPositioning、ReadPinning、协议/客户端/应用 qualification。`Unknown`、`Unsupported`、`NotQualified` 不同；绑定 Connection Revision 与 capability epoch，不能只设 `supports_read/watch=true`。

| 来源 | 枚举与同步 | 读取/权限关键限制 |
| --- | --- | --- |
| Local | 目录迭代器；OS 事件加校准；网络挂载降级 | 原始名字和 FD 身份；root 替换重新授权；现有 fd+fstat/witness 不等于不可变内容 |
| S3 | delimiter+token；object/prefix 同名可共存；无已配置 feed 时轮转扫描 | ETag 是不透明 validator；具体 endpoint 的条件/版本语义独立验证；AWS 强一致 LIST 不等于多页快照，也不覆盖所有兼容服务 |
| HDFS | NameNode list；inotify 只有客户端/权限/范围/gap 语义经验证才开放 | Host NN / Worker DN 分离；逐操作 token；文件 ID、block vector、snapshot 等 witness 保证另行决定 |
| SFTP | OPENDIR/READDIR/CLOSE；连接内 handle；基础 v3 无通用 watch/跨连接续页 | offset/length READ 不给条件版本；host key 信任独立；不默认 shell、agent、隧道、ambient SSH config/key |
| FTP/FTPS | MLSD 数据流，通常中断重扫；EOF 后还须最终控制回复；可用 facts 按协商 | REST 仅起点，没有原生终点/版本条件；控制与数据通道各须保护；PASV/EPSV 派生端点受授权；550 可能无权限而非不存在 |

目录协议的真实名称/locator 保留原字节与比较规则，展示字符串不作授权 key；不 lossy 转换后访问，不把所有对象包装为 PathBuf。SFTP 的 LSTAT/REALPATH 加路径前缀检查不等于服务端 chroot，也有中间目录替换竞态。FTP `unique`、SFTP handle、本地 inode 均不可自动变成持久内容版本。

`ObservedFingerprint` 可保存 size/mtime/validator/native ID及来源精度，只用于失效提示。`TargetRevision` 由具体 Source Admission 建立，其含义是符合该 source-specific policy 的保证，不统一宣称不可变快照。前后 stat 相同不能普遍排除中途混合读取；本地暂存可冻结收到的字节，不能反证原来源传输过程中未变。HDFS `.snapshot` 路径也不自动提供所需保证：历史 open-file capture、路径重绑和实际 block 请求都有待证明。本设计不选择 snapshot-only 或 closed-live。

因此“能浏览”“能按偏移读取”“满足某格式/操作的 source policy”分别准入。不满足读取资格仍可显示目录与候选，不悄悄放宽 Query或隐式整文件下载。

## 5. 身份、覆盖与恢复不变量

分开 Connection/Binding Revision、Mount authority epoch、ObservationLease/ViewEpoch/sequence、ListingSession/原生 cursor、ChangeSession/checkpoint，以及 Session/Job Generation。任何一种游标都不是另一种的替代品。普通目录变化不更新整个 Root authority epoch。Entry ID 是 Host 展示身份，不附带源读取权限。

条目身份拟由父身份、原始 locator/name、kind及可用原生 ID维护；有充分身份配对证据才把 rename 保持为同一项，否则删除+新增。同名替换不能继承旧读取授权。读取流程为锁内预留 → 锁外 I/O → 锁内验证 operation/epoch/授权仍有效 → 提交；迟到结果丢弃但其实际资源仍需结算。同目录只有一个 reconciliation 提交者，目录间可有限并发，dirty 合并。

完成、部分覆盖、截断、失败、取消分别表示。第一页未见、预算耗尽、permission denied、cursor 过期都不能删除旧项。只有合法完整覆盖才能产生缺失候选；无快照遍历需定点确认或下一轮复核。仅 stat 已知条目不能发现新条目，必须公平轮转覆盖兴趣范围。连续写入时只能声明持续核对，不假称获得某一时刻完整快照。

本地先建立监听并缓冲有界 dirty，再扫描，扫描期间受影响范围再核对；overflow/sleep/wake/reset 自动补扫。root 被替换、卷重挂或变成 symlink 时重新验证原身份，不能静默授权新对象。事件流 ready 不等于已经追上观察水位。远端通知只用于失效加速；重放 feed 的 checkpoint须在相应投影提交之后推进，gap自动重建。

UI patch 有 epoch/baseSequence，缺口触发 ResetRequired，旧缓存可显示但 freshness不能称当前。状态至少包括首段加载、部分可浏览、校准中、最近成功范围/时间、容量限制、离线、授权暂停。某页成功不能标记整个 Root已同步。临时网络失败/限流自动退避；信任变化/权限拒绝停止相应新操作，不无限重试或误报空目录；不反复弹密码框。

## 6. 性能、取消、识别和开源依据

共享 scheduler 分别约束每连接/Root/目录并发、实际请求与字节、认证、解析分配、FD/socket、cursor、事件、识别、retry和队列。可见首段优先，但给后台轮转保底份额；Open/Query保留资源。利用列表天然元数据，避免每项 HEAD/stat；不默认递归预扫整棵树。响应体、packet、单条名称和集合数在读取/分配前设限；UI页大小不是网络分配上限。

缓存先用有界内存页。不能为稳定 ID 留永久全目录 map；不能用全量 Vec后切页冒充分页。未持有全目录索引时，只保证已加载范围排序或后端保证的顺序，不提供假的全局排序。磁盘索引尚未决定，若采用须明确容量、隐私、失效和清理。

取消两阶段：request_stop 禁止新派发并阻止晚结果；drain 等实际任务、stream、handle、socket、parser终止。future drop/timeout不证明停止。SFTP CLOSE/channel清理、FTP控制/数据回复清理各有状态；无法恢复则 retire受影响连接。实际未完成资源持续计费。单操作drain、值最后Drop、source quiescence和Job account-zero分别证明。

远端无feed的完整扫描成本是 O(N)；刷新周期不能小于实际一轮成本而产生重叠风暴。低延迟目标只作待测参数，需计入 HDFS mint/renew、FTP数据连接/TLS、SFTP握手和read-ahead。恢复前台/网络/授权后提高现有兴趣优先级，配置恢复本身不启动登录。没有远端push能力时，不承诺任意大目录固定秒级完整新鲜。

湖仓分三层：名称/marker候选 → 显式Open的格式验证 → Catalog/表协议决定当前版本。Host优先消费已有列表或有限marker metadata probe；内容读取仍走已授权Worker。权限失败/超时/预算耗尽不是negative；缓存绑定相关观察依赖和规则版本。多个格式命中保留歧义。Iceberg不能取最大metadata文件名推断当前表；Delta checkpoint不是最新commit，catalog-managed变体可能需要Catalog权威。Catalog返回的URL仍须重新过端点、Connection、范围和source admission。浏览更新只提示来源变化，不改写已打开Session/Run。

开源借鉴：KIO协议列举与KCoreDirLister目录投影分离；VS Code provider/watch生命周期；Watchman clock/reset；Syncthing事件加周期校准；OpenDAL流式lister和capability；object_store 0.13.2可选分页接口；rclone可选ChangeNotify及缓存失效。限制：VS Code readdir、object_store delimiter高层、部分SSH便利API会返回完整集合；TTL不主动同步；统一range接口不证明FTP原生区间读取；monitor方法不保证后端实现。未选新依赖，未对这些项目做benchmark。

## 7. 暂定迁移与验证

A：先固定身份/sequence/coverage、锁外I/O与cursor；Local/S3行为不退化。B：两者接入coordinator、自动同步、预算和恢复。C：HDFS并行对齐Host Namespace与Worker Source两个接点，各自过已有gates，不等待FTP库选型。D：FTP/SFTP先做有界只读浏览试验，读取资格独立证明。E：Catalog和湖仓组合逐项采用。

验收要覆盖：扫描每个await处create/delete/rename；首屏后更早key插入；同名替换；无序遍历重复/缺失；100k/1m目录；畸形大响应/非UTF-8；watch overflow/feed gap；断线/休眠；授权/信任/expiry/late response；多窗口隔离；取消实际drain；不误删/不假完整；后台公平；峰值native/WebView内存、首批延迟、完整轮转时间、请求/认证/字节及清理后资源。Mock不代native，有限fixture不代生产输入边界。

## 8. 请重点裁决的缺口

1. **有限内存和稳定身份**：只保留有限页时，如何保持选中/展开项及跨页重复消除？无序流重新扫描怎样回到已回收窗口？是否必须限定身份稳定范围，或提供受限磁盘索引？请给最小可实现算法，拒绝隐含O(N)永久状态。
2. **大目录活性**：FTP/SFTP没有可靠跨连接续列，长轮次可能超过操作deadline或凭证有效期。不断重启是否永远到不了尾部？如何明确终止条件、能力退化和可浏览范围，而非声称最终一定收敛？
3. **删除与ABA**：非快照列举的完整轮次加第二次缺失是否足够？定点probe也可能竞态或语义含混。如何定义可证明的“从当前投影移除”与“对象已永久不存在”，既不误导又不永久保留幽灵项？
4. **扫描/事件/投影三个水位**：watch无可靠barrier、事件持续到达、IPC背压或Reset同时出现时，如何避免永远无法提交或错称caught-up？哪些水位只属本地观察而非存储快照？
5. **共享边界**：缓存共享与单操作请求合并是否仍能保住owner/Binding/revocation独立性？怎样最小化状态，不把观察租约变成永续认证？哪些层应先完全不共享？
6. **错误与恢复闭环**：服务端权限改变、能力漂移、SFTP host key变化、FTP回复不确定、HDFStoken获取失败后，谁恢复、何时恢复、何种信息需要用户处理？避免手动刷新是否需要独立网络健康通知？
7. **来源保证与产品一致性**：应怎样为每种已接受source policy表示准确保证，避免把本地fd等价于强条件读、或因SFTP无ETag便机械要求所有来源不可变？格式真正需要什么由谁声明和验证？
8. **结构是否过度**：单个StorageBrowser深模块、多个端口、registry与Catalog seam是否已足够，是否有可合并/必须拆出的边界？提出最少能应付五类来源的接口，不能靠万能client绕过权限。

## 9. 可选核对资料

仓库资料（相对仓库根目录；本文已概述所需上下文）：

- `docs/research/storage-browser-design-20261029.md`
- `docs/research/storage-browser-layered-architecture-20261029.md`
- `docs/research/storage-browser-abstractions-oss-20261029.md`
- `docs/research/storage-browser-sync-oss-20261029.md`
- `docs/research/storage-browser-sftp-ssh-20261029.md`
- `docs/research/storage-browser-ftp-ftps-20261029.md`
- `docs/decisions/0210-choose-checked-native-hdfs-and-bundled-kerberos.md`
- `docs/decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md`
- `docs/research/hdfs-source-contract-code-seams-20261026.md`
- `docs/research/hdfs-snapshot-source-admission-20261027.md`

一手资料入口：[Apple FSEvents](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html)、[S3 ListObjectsV2](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html)、[SFTP v3 draft](https://www.ietf.org/archive/id/draft-ietf-secsh-filexfer-02.txt)、[FTP RFC 3659](https://www.rfc-editor.org/rfc/rfc3659.html)、[FTPS RFC 4217](https://www.rfc-editor.org/rfc/rfc4217.html)、[KCoreDirLister](https://api.kde.org/kcoredirlister.html)、[Watchman subscribe](https://facebook.github.io/watchman/docs/cmd/subscribe)。既有笔记保留其他精确链接；实时上游页面可能变化，采用时仍须冻结版本并核验。
