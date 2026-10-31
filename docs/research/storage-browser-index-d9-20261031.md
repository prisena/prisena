# 通用存储浏览器：超大目录的有界索引（D9 / WP13）

日期：2026-10-31。状态：**设计调研与推荐，已由协调者按 owner 授权委托（2026-10-31）采纳为 [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md)**；不是已实现能力、测量结论或 native 验收。协调者采纳时另加一条 parity 规则（ADR-0243 第 2 条；[执行计划](storage-browser-execution-plan-20261029.md)第 2 节补充（二））：WP-P 测出新路径在任何来源上可达的条目少于旧路径，或者排序不如旧路径时，视为 T1 已满足，WP13-A/WP13-C 成为 WP-F 的前置候选，差距须在 WP-F 之前补齐或明确接受。

**入库说明（2026-10-31，评审修复）**：
- [ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) 按阶梯分门槛：WP13-A、WP13-B 只需要 T1 与 T4（T2 指的正是它们不够，所以不适用于它们）；WP13-C 需要 T1–T4，其中 T2 指 A、B 不够；WP13-D 需要 T5、已有 WP13-C 与新 ADR。parity 例外只适用于 WP13-A、WP13-C：T1 视为满足，T4 中“WP-F 已合并”一项不再要求，其余门槛照常。下文第 5.2 节的表述按此理解。
- 第 5.2 节判定节点中的“CP3”在 ADR-0243 中改为“WP-F 合入时”，因为 WP-H2 已移出 CP3。
- SFTP 的可达上限按代码改正为约 20 万项（第 2.3 节），索引构建 Slice 的提议补上了批次上限（第 6.1 节第 4 条）。
- 执行计划把 WP13-C 的三段改称 WP13-Ca（CR）、WP13-Cb（核心）、WP13-Cc（前端），以免与 HDFS 的 Stage C1/C2 混淆；本文第 6.1 节的“WP13-C1”即 WP13-Ca。代码基线为 main `6b3373ea`（参考 worktree `sb-main-ro`）。本文补充[完整设计](storage-browser-complete-design-20261029.md) §6.2–6.3 与[执行计划](storage-browser-execution-plan-20261029.md) §2 的 D9、§4 的 WP13。文中“推断”指由代码或公开资料推出、尚未实测的结论。

## 0. 结论

**推荐：现在不实现任何索引。** v1 保持纯窗口模式，只做文档落地和一条防误用回归测试；把可测的触发条件写进 ADR-0243。触发后按阶梯实施：

1. 先用不落盘的办法：有序源按需前向翻页，加 StartAfter 回看重定位；整目录的搜索、计数、top-K 走有界流式遍历；
2. 仍不够时，做**有配额的内存索引**；
3. 只有实测证明内存配额装不下真实需求时，才做磁盘溢出，并受 ADR-0243 写定的磁盘底线约束。

理由要点：

- **没有需求记录。** map #912 中没有任何超大目录回看、排序或搜索的需求；新路径仍要用 `PRISENA_STORAGE_BROWSER=1` 开启，任何来源都还没有通过 native 验收。
- **现有 UI 已经如实披露。** UI 写明“目录太大，未完整列出”“更早的条目已不再显示”，也没有提供排序或搜索入口，因此不存在冒充全局能力的风险。
- **一部分限制不需要索引就能解决。** 有序源可以用 StartAfter 重定位；搜索、计数、top-K 可以用流式遍历。
- **在 Host 进程内用 SQLite 做磁盘索引，代价比完整设计 §6.3 预想的高。** 能用的只有 vault 的 SQLCipher 构建：它在编译期固定 `TEMP_STORE=3`；`cipher_memory_security` 是进程全局开关，只能打开、不能关闭，打开后每次 SQLite 分配都要 mlock，每次释放都要先填随机数再 munlock；`cipher_default_*` 也是进程全局设置。
- **应用目前不把任何目录列举写入磁盘。** 索引将是第一个这样做的组件，带来新的隐私面。
- **按 ~100 B/行推断，1M 项的紧凑内存索引约 100 MB。** 这在 D8 现有的每 Root 512 MiB 预留之内，而且没有磁盘残留、清理、加密密钥或与 vault 共存的问题。

## 1. 问题与约束

D9 要回答：超大目录超出驻留窗口时，是否、何时、在什么边界内允许 Storage Browser 保留整目录状态，以支持任意回看、全局排序、完整搜索和精确计数。

已有原则（完整设计 §6.2–6.3 第 199–216 行）：

- 第一阶段不引入磁盘索引；只有产品需要在无序超大目录里任意回看、全局排序或完整搜索时，才增加独立、有容量上限的索引模式；
- 必须明确磁盘隐私与清理方式；
- 不复用 credential vault 的数据库或密钥，也不声称安全擦除；
- 索引不能恢复后端已经不存在的 continuation，也不是快照；
- 索引模式不用于 HDFS。

仓库约束：

- 跨 WebView 的类型只在 Rust 定义，`contract.rs`/`wire.rs` 只经 CR 修改（执行计划 §5.2）；
- 没有依赖决策不新增依赖；
- 秘密不进 WebView；
- Host 依赖图受 `scripts/check-host-graph.sh` 约束：只允许列出的 Host 包，`prisena-credential-vault` 在其中（第 21 行）；
- 设置与 Workbench State 不持久化 Root 引用或列举：`docs/ARCHITECTURE.md:3647`，以及 `docs/ARCHITECTURE.md:3675` 写明 “holds no path, Root, Session, Tab, Run, evidence or secret”；
- 术语表明确拒绝 “persisted bucket inventory” 这一说法（`CONTEXT.md:67`）。

## 2. 现状：百万项目录里做不到的事

### 2.1 共同界限（D8 提议值）

| 轴 | 数值 | 位置 |
| --- | --- | --- |
| UI 窗口 | 默认 50，最大 500 行 / 4 MiB | `policy.rs:368`，`contract.rs:2267–2268` |
| native 批次 | 500 项 / 8 MiB | `policy.rs:369`，`settle.rs:302` |
| 驻留（每个目录 lease） | 20,000 行 / 32 MiB | `policy.rs:373`，`contract.rs:2269` |
| pin | 500 / 4 MiB | `policy.rs:374` |
| 目录 lease、游标 | 256 / 256 KiB；1,024 / 1 MiB | `policy.rs:375–376` |
| Slice | 45 s、4,096 次请求、2,000 批、1,000,000 项、64 MiB 源字节、32 MiB 付费保留 | `policy.rs:409–421` |
| 重启 | 1 次；受限范围重新资格化 600 s；流背压 2 s | `policy.rs:514–523` |
| 预留层级 | 每 Root 512 MiB、每 Window 1 GiB、进程 2 GiB | `policy.rs:503–507` |

这些都是“提议值，待复核”（ADR-0238 的 D8 一节）。WP-P 的测量可能修正它们。

### 2.2 造成限制的核心规则

1. **未读的行不能回收。** `apply_reclaiming` 只回收当前窗口之前、已浏览过的行（`projection.rs:253–255`、`470–481`；`browser.rs:2257–2268`）。runner 不等 UI 推进，持续取批次（`settle.rs:300–306`）。驻留集合被未读行填满后：
   - 提交失败，返回 `ResidentCapacity`；
   - 续列被丢弃，状态变为 `Partial{restart_required: true}`（`browser.rs:1643–1655`），进而变为 `CoverageLimited`（`reconcile.rs:448–478`）。

   之后 `next` 消失。单元测试 `full_resident_capacity_keeps_the_current_prefix_and_reports_partial_coverage` 正是这一行为（`core_tests.rs:3067–3109`）。
2. **回看只限驻留行。** 核心发布的 `BrowserNavigation` 固定为 `mode: ResidentWindow`，`relocation` 为 `RetainedOnly`，重绑定后为 `Unavailable`（`browser.rs:1191–1199`）。`AtAnchor` 指向已回收的窗口时，返回 `AnchorEvicted{relocation}`（`browser.rs:847–853`、`delivery.rs:131–139`）。wire 中预留了 `SourceKeySeek`、`IndexedWindow`、`QuotaIndex`，但都没有被使用（`wire.rs:500–514`）。
3. **排序和过滤只作用于驻留行。**
   - `NameWithinRetainedWindow` 只排序驻留行；`name_filter` 是对显示名的 `contains`（`projection.rs:610–640`）。
   - 契约写明 `name_filter` 是“projection filter, never a provider query”（`wire.rs:600–603`）。
   - `NameWithinQualifiedIndex` 直接以 `UnsupportedProjection` 拒绝（`browser.rs:553–556`）。
4. **没有目录总数。** `BrowserCoverage` 只有本次观察数和各类遗漏数（`wire.rs:347–357`）。
5. **重启不会越过同一前缀。** 前向重启只能从头开始：`browser.rs` 中 `queue` 用 `EnumerationStart::Beginning`；只有 S3 窗口校准的 KeyRange 才用 StartAfter。重启 1 次之后进入 `ProgressLimited(RepeatedNoProgress)`（`reconcile.rs:480–526`）。
6. **前端不提供排序或搜索。** 前端只发送 `{sort: "sourceOrder"}`，不带 `nameFilter`（`useStorageBrowser.ts:306`）。覆盖受限、回看不可用都已有披露（`en.ts:2089`、`2101–2106`）。

### 2.3 逐来源：1M 项目录

| 来源 | 前向可达（一次观察） | 回看 | 排序 | 搜索 | 计数 |
| --- | --- | --- | --- | --- | --- |
| Local（APFS/HFS+） | 每次遍历最多检查 10,000 项（`driver/local/mod.rs:26`、`49`；`operation.rs:591`、`634`、`851`），取到的是 getattrlistbulk 按 hash 序返回的前 10,000 项，不是按名字的前 10,000 项。到上限后不转移续列，状态为 `CoverageLimited(entries)`。WP8 的 1M 测量也是“已消费 10,000 项 / 35 次 bulk 读”（ARCHITECTURE 的 Local D8 表）。 | 10,000 项全部驻留（少于 20,000），可以来回翻；其余约 990,000 项不可达。 | 无全局序（`mod.rs:751`）。 | 只能在驻留行内。 | 只有本次观察的计数。`ATTR_DIR_ENTRYCOUNT` 可以给出卷报告的总数（推断，需实测）。 |
| S3 通用桶 | 按 key 的 UTF-8 无符号字节序；token 可以跨 Slice，也支持 StartAfter（`s3/mod.rs:652–666`）。但因 2.2 第 1 条，实际约到前 20,000 个 key 就进入 `CoverageLimited(memory limit)`；用户在列举进行中快速翻页才能越过（代码推断，WP13-M 实测）。WP9 的测量把 `logical_requests` 设为 1，绕开了这一点（`s3/tests/wp9.rs:183–185`）。 | 驻留内可以回看。窗口一旦被回收，返回 `retainedOnly`，尽管协议本身支持 StartAfter（refresh 已经在用它做窗口校准，`s3/refresh.rs:9–16`）。 | 源顺序就是按名字升序；没有降序，也不能按大小或时间排序。 | 没有子串搜索。服务端 `prefix` 可以做前缀查询，但现行契约不允许把 `name_filter` 当作 provider query。 | ListObjectsV2 没有目录总数（KeyCount 只是单页）。 |
| S3 兼容端点 | 顺序与一致性为 Unknown，只能 `ForwardOnly`（`s3/mod.rs:652–666`）；约 20,000 项后受限。 | 只限驻留。 | 无。 | 无。 | 无。 |
| HDFS | 按 Java 有符号字节序；每目录最多 5,000 可见、每次遍历最多检查 10,000（`contract.rs:2318–2319`；`HDFS_REMOTE_READING.md:94`）。`RestartOnly`，游标不出 Slice（`hdfs/mod.rs:517–520`；`HDFS_REMOTE_READING.md:104`）。 | 5,000 项内。 | 有符号字节序：中文名排在 ASCII 之前，不是按用户语言排序。 | 无（getListing 不带过滤）。 | `remainingEntries` 是 ServerReported 的剩余数，只在 Driver 内部使用，没有进入 wire。 |
| SFTP v3 | 按服务器顺序；`RestartOnly`（`sftp/mod.rs:470–472`）。每次遍历都是新的 SSH 连接加登录，每个 Connection 每分钟最多 4 次。约 20,000 项后受限。即使没有驻留上限，通用 Slice 也会截止：1M 项约需 10,000 次 READDIR、读入 154.5 MB（WP10a 验证记录）。入库修正：最先截住的是 2,000 批的上限（`policy.rs:486`）。SFTP 的一批不跨两个 READDIR 回复（`sftp/operation.rs:10`、`:1250`），每个回复约 100 项，所以约在 20 万项处停下；4,096 次请求和 64 MiB 要到约 40 万项才会截止（推断，WP13-M 第 3 项实测）。 | 驻留内可以回看；之外是 `retainedOnly`，只能“从头重列”。 | 无。 | 无。 | 无。 |
| FTPS（MLSD） | 同 SFTP。`begin` 只接受从头开始的整目录列举（ARCHITECTURE FTP 一节）。Pure-FTPd 默认 `-L 2000:5`，会在 2,000 项处由服务端截断，状态为 `KnownTruncated`（`spikes/storage-browser-ftp/README.md:100–102`）。 | 同 SFTP。 | 无。 | 无。 | 无。 |

结论：今天能做的是浏览 1M 项目录的前 5,000 至 20,000 项。哪一段可达由来源决定：有序源是名字最小的一段，无序源是服务端最先返回的一段。回看限于这一段内；排序、搜索和总数都没有。UI 如实写明了不完整。

## 3. 索引能解决什么、不能解决什么

| 能解决（一次有效遍历完成且配额足够时） | 不能解决 |
| --- | --- |
| 已列出范围的任意回看，不再受 20,000 驻留行和 `RetainedOnly` 限制 | 不可续列来源超出一次操作的部分。SFTP/FTPS/Local 的遍历必须在一个操作内完成，索引不制造续列（§6.3 第 5 点） |
| 已索引范围内按名字、大小、时间做全局排序，升序或降序 | 服务端截断与跳项：Pure-FTPd 的 `-L`、ProFTPD 的 HideFiles、OpenSSH 跳过 lstat 失败的项。这些只能记为 KnownTruncated 或 ServerReported |
| 已索引范围内的完整名字搜索 | 快照语义。分段遍历不是原子快照；一个索引代次只是“某次遍历的观察” |
| 已索引范围内的精确计数和精确去重 | 建好之后的变化。要靠重建或校准，索引本身不实时 |
| 同一目录的多次查询不必重复网络遍历 | 不存在证明。索引里没有，不等于源里已删除；只有 Qualified 范围例外 |
| 无序来源上，“整目录”问题的网络成本从“查询数 × N”降到一次 N | 源授权。索引行不授予 Open，也不能证明 `SameObservedObject` |
| | HDFS：契约禁止，而且有更好的 startAfter 路线 |
| | 跨重启复用：索引归会话所有 |

**不需要索引就能解决的部分**（构成第 5 节的阶梯）：

- 有序源（S3 通用桶；HDFS 需其 owner 修订之后）的无限前向和任意回看，可以用按需前向加 StartAfter 重定位，内存只需一组有界的稀疏检查点；
- 整目录的子串搜索、计数、top-K（最大、最新等），可以各用一次有界流式遍历回答，内存只占 O(匹配数) 或 O(K)；
- 计数：Local 可以评估 `ATTR_DIR_ENTRYCOUNT`（推断）；HDFS 可以用首批的 `remainingEntries`（ServerReported）。

真正**只能靠索引**的是两类需求：在无序来源上，对一个完整的排序结果自由滚动；或者反复查询而不愿每次重新遍历。

## 4. 方案比较

| 方案 | 做法 | 评价 |
| --- | --- | --- |
| A：现在做 §6.3 的磁盘索引 | 用 SQLite/SQLCipher 落盘，带配额和代次 | **否决。** 没有需求记录；新路径尚未成为默认；要改 CR、核心、前端，规模 L；带来新的隐私面。Host 内唯一可用的 SQLite 是 vault 的 SQLCipher 构建：`TEMP_STORE=3` 写死（vault 自己断言，`prisena-credential-vault/src/database.rs:159–164`），`cipher_memory_security` 是全局的且只能打开（pin 的 `sqlite3.c:111087`、`114127–114134`）。vault 开启它之后（`database.rs:117`），索引的每次分配都要 mlock，每次释放都要 munlock（`sqlite3.c:111646–111670`）；`cipher_default_*` 也是全局的（`sqlite3.c:111080–111086`） |
| B：现在做内存索引 | 有配额的紧凑数组 | **暂缓。** 同样缺需求，也同样要改 CR、核心、前端；但这是触发后的首选 |
| C：延后，按触发条件和阶梯实施（**推荐**） | 现在只做文档和回归测试；触发后先做不落盘的替代，再做内存索引，最后才是磁盘 | 不增加隐私面、依赖或契约；先用最便宜的手段覆盖大部分需求 |
| D：直接提高驻留或扫描上限 | 把 `resident.count` 或 Local 的 scan 提到 1M | **否决（作为索引的替代）。** 驻留行约 0.5–0.6 KB：WP8 的 10,000 行 Rust 堆峰值为 6.33 MB（含基线），按此推断 1M 行约 500–600 MB，超过每 Root 512 MiB；回看和排序问题也没有解决。上调 Local 的 scan 可作为 WP13-A 的选项，由 WP-P 的数据决定 |
| E：永不做 | 关闭 D9 | **否决。** 无序百万项目录（数据交换用的 FTP/SFTP 落地目录）是现实存在的形态；保留触发路径的成本很低 |
| F：跨重启持久化索引 | 下次启动直接复用 | **否决。** 列举会长期留在磁盘；无法证明索引对新的 Binding 或 Revision 仍然有效；术语表也拒绝“持久化清单” |
| G：明文磁盘索引 | 放在临时目录，不加密 | **否决。** 这会是第一个落盘的列举，崩溃残留可读 |
| H：跨窗口或跨 owner 共享索引 | 一份索引供多个 lease 使用 | **否决。** 授权语义不同；§11 规定不做跨 owner 合并 |

## 5. 推荐与触发条件

### 5.1 推荐

现在：

- ADR-0243 记录范围决定和触发条件；
- 文档落地；
- 一条核心回归测试，保证在 D9 触发之前不会意外宣称索引能力（卡片 WP13-0）；
- WP-P 增补触发所需的数据（WP13-M）；
- 可选：补一句顺序披露（WP13-U）。

### 5.2 触发条件

| ID | 条件（可测） | 由谁判断、用什么数据 |
| --- | --- | --- |
| T1 需求 | #912 或其子 issue 里至少有一条具体记录：一个目录的项数超过该来源的可达上限（Local 10,000、HDFS 5,000、其他 20,000），用户需要其中一种能力：(a) 回看已列出但已回收的范围，(b) 按名字、大小或时间的整目录顺序，(c) 完整名字搜索，(d) 精确计数。记录要写明来源类型、目录项数、所需能力 | 协调者记录并归类。数据来自 owner 的 native 验收：验收包里加一步，打开一个 ≥100k 项的目录（WP13-M），由 owner 判断现有覆盖披露是否阻碍其工作流；也可以来自 owner 或用户的直接报告 |
| T2 更便宜的手段不够 | 需求属于“无序来源上对完整排序结果自由滚动”，或者 WP-P 测得一次遍历超过 30 s（提议值），使得反复流式查询不现实。有序源只走 WP13-A | 协调者。数据来自 WP-P 的单次遍历耗时，以及 T1 记录中的需求类型 |
| T3 可行 | 目标来源与规模下，一次有效操作能完成遍历。RestartOnly 来源（SFTP/FTPS）要在单个“索引构建 Slice”内完成（提议 wall ≤ 300 s，见 6.1.4），用注入 RTT 25、50、100 ms 测；S3 与 Local 可以跨 Slice，以总耗时 ≤ 5 min / 1M 为界（提议值） | 协调者。数据来自 WP-P 或 WP13-M 的测量，用容器 harness 加 netem（SFTP harness 已有 +25 ms 场景） |
| T4 就绪 | WP-F 已合并（新路径成为默认），目标来源的 owner native 验收已通过，D8 数值已按 WP-P 修正 | 协调者，依据合并状态和验收记录 |
| T5 磁盘（仅 WP13-D） | 在 C 级内存索引上线之后，T1 中记录的目录按实测字节/行超过内存配额，而且 D8 的每 Root 和进程预留内放不下更大的配额 | 协调者，依据内存索引原型测得的字节/行和 T1 记录 |

**判定节点**：WP-P 结果发布时、owner native 验收包完成时、CP3，以及任何一条 T1 报告到达时，协调者在 #912 记录一次 go/no-go 并附数据链接。owner 可以随时推翻。

### 5.3 阶梯：触发后做什么

| 需求（T1 类型） | 来源 | 先做 | 仍不够时 |
| --- | --- | --- | --- |
| (a) 回看、前向越过 20,000 | S3 通用桶；Local 的前向 | WP13-A：按需前向（批次边界暂停并转移续列）；S3 再加 `SourceKeySeek` | Local 的回看用 WP13-C |
| (a)(b) | HDFS | 不在本 lane 范围。要先由 HDFS owner 修订跨 Slice startAfter，再接 WP13-A | 不做索引 |
| (c)(d)，以及按大小或时间的 top-K | Local、S3、SFTP、FTPS | WP13-B：流式搜索、计数、top-K | WP13-C |
| (b) 对完整排序结果自由滚动；或反复查询 | Local、SFTP、FTPS、S3 兼容端点 | WP13-C：内存索引 | 满足 T5 时才做 WP13-D 磁盘溢出 |

## 6. 触发后的设计

### 6.1 有配额的内存索引（WP13-C，首选）

1. **激活。** 用户在某个目录上显式执行“建立索引以排序和搜索”。这是一个 ForegroundDirect 手势，由 native 手势派生（ADR-0238 第 16 条）。不自动建立，不在恢复时重建；文档重载后也不继承。
2. **来源。** 支持 Local、SFTP、FTPS、S3（通用桶与兼容端点）。HDFS 拒绝：现行 HDFS 契约有 5,000/10,000 上限，游标不出 Slice，也不建索引（`HDFS_REMOTE_READING.md:94`、`104`、`120`）。HDFS 返回 `UnsupportedProjection`，附有界的资格原因。
3. **结构**（每个索引代次一份，不可变）：
   - 原始名字放进一段连续 arena：`Vec<u8>`，保留原始字节，不截断；
   - 定长行：名字偏移、长度、facet、kind、可选 size、mtime（含精度）、Local 的可选身份见证；
   - 按名字、大小、时间的排列数组按需构建并缓存：每种排序是一个 `Vec<u32>`，每行 4 B，最多 3 种；
   - 发布前按 `(raw name, facet)` 排序并检测重复。重复保留第一项，并计入索引状态；facet 不同的同名项（S3 object 与 prefix）不合并。

   估算（推断，原型实测）：60 字节的名字，每行约 88 B 加排列数组 12 B，1M 行约 100 MB。
4. **构建。** 一次完整 Pass 的批次写入正在构建的代次，不进驻留窗口；驻留窗口照常显示首屏和进度（“正在索引… N 项”）。
   - RestartOnly 来源必须在一个“索引构建 Slice”内完成。这是 D8 的增补提议：wall 300 s，entries 等于行上限，源字节 512 MiB，16,384 次请求，批次上限足以覆盖目标目录（入库补充：SFTP 的一批不跨 READDIR 回复，1M 项至少约需 10,000 批，而通用 Slice 只有 2,000 批），保留字节等于索引配额。它仍是一个有限操作；SFTP/FTPS 只登录一次，照常计入每 Binding 的获取预算。
   - S3 与 Local 沿用可转移的续列，跨多个 Slice 构建。
   - 超出时间、请求、字节、配额或行数任一上限，状态为 `Partial{reason}`：已收集的部分照常可排序、可搜索，但明确标注“只覆盖 N 项”。
5. **配额**（提议值，原型实测后修正）：
   - 每个索引 128 MiB 且 ≤ 1,000,000 行；进程合计 256 MiB；
   - 同一时间最多 1 个索引在构建；
   - 增长之前向 scheduler 预留 `LiveResources.bytes`（计入每 Root、每 Window、进程三级），预留失败则 `Partial(IndexCapacity)`；
   - 重建时，新旧代次的合计如果会超出配额，构建开始时就释放旧代次，视图退回驻留窗口并标注。永不越过配额。
6. **代次与新鲜度。** 代次一旦发布就不可变，带有该 Pass 的 `CompletenessBasis`、观察区间、能力 epoch、目录 binding epoch 和遗漏数。
   - v1 不做增量校准：重建只靠显式手势。以后若加预算化校准，需另行设计。
   - 驻留窗口模式照常校准。窗口一旦观察到变化，索引视图标为 `Stale`（“可能已过时”）。
7. **生命周期与清理。** 索引归属于观察 lease，内存在以下任一事件时释放：
   - lease 释放；
   - 文档重载导致旧代次退役（§9）；
   - Root 移除、Window 关闭；
   - Forget Mount、Connection 删除或撤销；
   - 重绑定：旧投影保留为“配置已更改”，Root 下一次激活时释放；
   - 目录 binding epoch 变化（目录被替换）、能力 epoch 变化、policy epoch 变化；
   - 应用退出。

   内存索引不落盘，因此没有残留、扫除或擦除方面的声明。macOS 的 swap 是加密的；这一点属于平台事实，不是 Prisena 的保证。
8. **与 vault 锁定的关系。** 两者独立。锁定不会清除已有索引：已获得的观察照常可读，与驻留窗口在锁定后的语义一致（ADR-0152：锁只阻止后续获取）。重建需要新的凭证获取，锁定时暂停为 `CredentialUnavailable`，解锁后按现有策略恢复。索引不读写任何 vault 文件。
9. **跨窗口与跨进程。** 每个 lease 有自己的索引；两个窗口索引同一目录，就各建一份，合计受进程配额约束。不跨 owner 共享，不跨进程，不跨启动。
10. **与观察契约的关系。**
    - 索引行是“Pass g 在区间 [start, end] 内的观察”。它不是当前状态；建索引也不会把 ServerReported 升级为 Qualified。
    - 索引里没有某项，不推出 `NotFound` 或删除；只沿用该 Pass 的 basis 规则。
    - 从索引行 Open 时，只能用 `CurrentNameBinding`，由源准入重新解析；`SameObservedObject` 一律拒绝。
    - 识别只对可见窗口做扩展名提示，不对百万行做 marker probe。
    - wire 需要一次 CR（6.1.11）。
11. **CR 草案**（WP13-C1）：
    - `BrowserQuery.projection: Option<BrowserProjectionMode>`，缺省为 `ResidentWindow`，与现有前端兼容；
    - `BrowserSort` 增加 `SizeWithinQualifiedIndex`、`ModifiedWithinQualifiedIndex`，另加 `descending: bool`；
    - `BrowserViewStatus.index: Option<BrowserIndexStatus>`，字段为 `generation`、`state`、`indexedEntries`、`duplicateEntries`、`completedAtUnixMs`、`basis`、`bytesUsed`、`bytesLimit`。`state` 取 building、complete、partial{reason}、stale 之一；
    - `BrowserLimitReason::IndexCapacity`；
    - 索引视图的 `navigation.mode = quotaIndex`，`relocation = indexedWindow`；
    - 搜索语义写进契约：区分大小写，匹配显示名的子串，与现有 `display.contains` 一致。
12. **UI。** 索引视图是一个单独的模式，可以与“实时列表”来回切换；排序菜单和搜索框只在索引视图中出现。状态行示例：
    - “已索引 1,000,000 项 · 14:05 · 按服务器报告 · 之后的变化不会显示”；
    - 部分索引：“已索引 412,000 项（达到内存上限）· 排序与搜索只覆盖这些项”。

    索引行不混进实时窗口。文案放在 `storageBrowser.index.*`；数字和时间通过 i18n formatter 输出。

### 6.2 磁盘溢出（WP13-D，仅在满足 T5 时，需新 ADR）

如果真要落盘，必须满足 ADR-0243 第 5 条的底线。推荐实现如下，以原型 D0 的结果为准。

- **位置。** 在 `std::env::temp_dir()` 规范化后的路径下（macOS 上是按用户的 `$TMPDIR`），由 Host 创建一个 0700 的进程私有目录 `prisena-browser-index-<random>`，内放 `owner.lock`（flock）与每个索引一个文件。这沿用 Worker scratch 的做法（`scratch_directory.rs:88`，ADR-0216 第 6–7 条）：descriptor-relative、不跟随链接；清理有上限，最多 16,384 项、深度 32、2 s。启动时扫除没有活 owner 锁的旧目录，同样有界、不跟随链接。是否需要显式排除出 Time Machine 备份，由 D0 核实。
- **格式与依赖。** 不新增包。
  - 首选：现有 pin 的 `rusqlite =0.40.2` 加 `bundled-sqlcipher-vendored-openssl`。它已经通过 vault 进入 Host 依赖图，`Cargo.lock` 不会多出包，但会多一条依赖边，需要随新 ADR 记录。
  - 如果放进新 crate，要同时把它加入 `check-host-graph.sh` 的 Host 包名单。
  - 备选：在现有 crate 上手写追加式 run 文件，加 AEAD。这条路代码量大，只在 SQLCipher 共存代价过高时考虑。
- **加密。** 每个索引用一把随机的 256 位 raw key（`getrandom`，用 `x'…'` 格式，不走 PBKDF2），只保存在进程内存，关闭时 zeroize。它与 vault 的口令或密钥没有任何派生关系，也不存进 vault。加密做不了就不落盘，没有明文退路。效果：崩溃残留是无钥密文，“不声称安全擦除”仍然成立。
- **与 vault 共存的硬规则。**
  - 只使用连接级 pragma；
  - 禁止 `cipher_default_*`、`cipher_memory_security`、`sqlite3_config`、soft/hard heap limit 和 shared cache；
  - 所有查询计划只走索引：用 `EXPLAIN QUERY PLAN` 断言不出现 `USE TEMP B-TREE`。因为 `TEMP_STORE=3`，临时 b-tree 会进内存，没有上限；
  - 二级索引在插入数据之前建好，不对已有数据的表做 `CREATE INDEX`；
  - 测试要证明：使用过索引之后，vault 的有效策略断言（`database.rs:133–164`）仍然通过。
- **配额与回收**（提议值）：
  - 每个索引 512 MiB，包括 journal 和临时文件；进程合计 2 GiB；
  - 用 `max_page_count` 卡住数据库大小；`journal_mode=MEMORY`，每个事务不超过一个 native 批次（500 行）；`synchronous=OFF`（索引可丢弃，崩溃后整份作废）；不用 WAL；
  - 建立前用 `statfs` 确认可用空间不少于配额加 1 GiB；
  - 代次是整份文件：新代次完成后原子切换，再删除旧文件；配额同时计入新旧两份。
- **清理时机。** 与 6.1 第 7 条相同，外加崩溃后的启动扫除。删除只做实际的 unlink 与 best-effort 残留处理，不声称擦除。
- **需实测（D0 原型）。**
  - 全局 memory security 打开时（每次分配 mlock，每次释放 munlock 加随机填充）的写入吞吐；
  - 1M 行的文件字节数（推断每行 190–330 B）；
  - 页查询和全扫描搜索的延迟；
  - 崩溃残留不可读，并能在下次启动时扫除；
  - vault 的断言仍然通过；
  - 临时目录被系统清理时的失败语义。

## 7. 安全与隐私分析

- **现在。** 不新增任何落盘、依赖、权限或 wire。浏览器仍然只在内存里保存有界窗口，与现有“设置与 Workbench State 不含 Root 引用或列举”的规则一致。
- **内存索引。**
  - 路径名只在内存里，不出现在日志或诊断中，wire 只携带有界窗口；
  - 秘密、内容字节、grant、token、原生续列都不进入索引；
  - 威胁模型仍是单一可信本地用户（ARCHITECTURE 安全一节）；
  - 内存压力由配额和进程上限约束；超出时变为 Partial，不会无界增长。
- **磁盘溢出。** 这会是应用第一个把远程列举写入磁盘的组件。缓解措施：
  - 每个索引用随机密钥加密；
  - 进程私有的 0700 目录；
  - 会话结束即删除；
  - 崩溃残留是无钥密文，启动时扫除。

  剩余风险：进程存活期间，同一用户的其他进程能读到内存（这本来就在威胁模型之内）；磁盘恢复工具不能解密。与 vault 共存的风险已列为硬规则。
- **授权。** 索引不授予源访问；Open 照常走源准入，并且必须重新解析。
- **HDFS。** 排除。

## 8. 有界性与预算

- 内存索引：每个索引的字节数和行数都有上限，进程合计也有上限，最多 1 个在构建；增长之前从 scheduler 三级预留；排列数组也计入配额。
- 构建 Slice 是有限操作，提议值见 6.1 第 4 条。它不能从 UI 续期，取消照常走 Stopping、Draining、Settled 的路径。
- 窗口投影仍然最多 500 行一窗。索引视图的 IPC 沿用现有事件与快照上限，不改变 `MAX_BROWSER_*`。
- 磁盘溢出：磁盘配额包括 journal 和临时文件；page cache 设为 `cache_size = -8192`（8 MiB）；事务不超过 500 行；FD 计入 scheduler（数据库、journal、目录共 3 个）。

## 9. 失败与恢复

| 情况 | 处理 |
| --- | --- |
| 构建中途超时，或请求、字节、行数用尽 | 状态 `Partial{reason}`，已收集的部分可用并标注；不自动反复重建，重建需要显式手势 |
| 配额或进程上限 | `Partial(IndexCapacity)`；构建开始之前就放不下时拒绝，并给出可读原因 |
| 凭证锁定、撤销、过期 | 已有索引照常可读并标注；重建按现有授权规则暂停或拒绝 |
| 信任变化（host key、证书） | 停止构建，进入 `TrustChanged`；已有索引保留并标注 |
| 目录被替换（binding epoch 变化） | 索引作废并释放 |
| 服务端截断（KnownTruncated） | 代次标为 KnownTruncated；索引不补全缺失的部分 |
| 文档重载、Window 关闭 | 随 lease 释放 |
| 磁盘溢出：磁盘满、文件被系统清理、崩溃 | 写入失败时变为 Partial 或 Unavailable，并删除整份；崩溃后由启动扫除处理 |

## 10. 验收场景（B-I）与证据类别

| ID | 场景 | 必须观察到 | 证据类别 |
| --- | --- | --- | --- |
| B-I1 | 窗口模式收到索引请求 | `nameWithinQualifiedIndex` 返回 `UnsupportedProjection`；`navigation.mode == residentWindow`，`relocation ∈ {retainedOnly, unavailable}`；浏览路径不写任何文件 | 设计正确性（WP13-0） |
| B-I2 | 生产 `proposed_v1` 下各来源的 1M 项目录 | 可达范围与 2.3 一致（Local 10,000、S3 约 20,000、SFTP/FTPS 约 20,000 或被请求、字节上限截住、HDFS 5,000 用 mock）；内存不随 N 增长；UI 披露 CoverageLimited | 性能（WP13-M）；协议库证明（SFTP/FTPS 容器） |
| B-I3 | owner 打开 ≥100k 项的 Local 目录和一个远程目录 | 披露真实；没有排序或搜索方面的误导；记录工作流是否被阻碍（作为 T1 数据） | 原生验收 |
| B-I4 | S3 1M key：前向翻到底，再回看到已回收的窗口 | 驻留不超过上限；`relocation = sourceKeySeek`，用 StartAfter 重取；key 没变时内容相同，变化的项作为新观察；请求数与访问的窗口数成正比 | 设计正确性 + 性能（WP13-A） |
| B-I5 | SFTP/FTPS/Local 1M 项，过滤后匹配 100 项 | 得到完整的匹配集合，状态为 `CompletedTraversal(ServerReported)`（相对于该 query）；内存为 O(匹配数)；匹配数超过驻留上限时如实标为 Partial | 设计正确性 + 协议库证明（WP13-B） |
| B-I6 | 内存索引：1M 项，名字 60 字节 | 字节数 ≤ 配额；构建耗时 ≤ 遍历耗时 + 2 s；排序 ≤ 300 ms；搜索 ≤ 200 ms；页查询 p95 ≤ 20 ms；记录 RSS 增量（均为提议值） | 性能（WP13-C2） |
| B-I7 | 配额或进程上限用尽；两个窗口同时索引 | 状态 `Partial(IndexCapacity)`，标注“只覆盖 N 项”；字节不越过配额；进程上限两个窗口共享 | 设计正确性 |
| B-I8 | 索引行的证据语义 | 带代次和 basis；不出现 Qualified 升级；不从缺席推出不存在；Open 只走 `CurrentNameBinding`，`SameObservedObject` 被拒 | 设计正确性 |
| B-I9 | 生命周期：lease 释放、文档重载、Root、Window、Forget、删除、撤销、重绑定、epoch 变化 | 索引账目在最终 Drop 后归零；重绑定时保留为“配置已更改” | 设计正确性 + 原生验收 |
| B-I10 | 构建中锁定 vault；锁定之后读索引 | 已有索引可读；重建暂停为 `CredentialUnavailable`；不触碰 vault 文件 | 设计正确性 + 原生验收 |
| B-I11 | HDFS 请求索引 | 被拒，附资格原因；不对 HDFS 发起额外的 RPC | 设计正确性 |
| B-I12 | 磁盘溢出：崩溃残留、配额、共存 | 文件是密文；启动时扫除；配额包含 journal；`EXPLAIN QUERY PLAN` 中没有临时 b-tree；vault 断言仍然通过；没有 `cipher_default_*` 调用 | 设计正确性 + 原生验收 + 性能（WP13-D） |

完整设计中的 B01（索引模式下的精确去重与配额）、B17（配额满、进程异常退出）分别由 B-I6/B-I7 和 B-I7/B-I12 承接。

## 11. 需要实测的项（由协调者安排）

1. **S3 前向可达**：生产 `proposed_v1`，loopback fake，1M key。预期驻留满 20,000 后进入 `CoverageLimited`。记录请求数，以及用户翻页节奏对可达范围的影响。
2. **Local 1M 全遍历**：只在测试专用策略里把 `scan_entries` 提到 1M，测 getattrlistbulk 的耗时与字节；同时测 `ATTR_DIR_ENTRYCOUNT` 是否可用、是否准确。
3. **SFTP/FTPS 1M 单次遍历**：WP11b 合并后用容器 harness，注入 RTT 25、50、100 ms，记录耗时、请求数、字节数，以及通用 Slice 在哪个项数处停下。已知 loopback 数据：SFTP 约 3.3 s、10,000 次 READDIR、154.5 MB；FTPS 约 2.1 s 或约 30 s。
4. **驻留行实测字节**：20,000 行时的值，用来校正“约 0.5 KB/行”的推断。
5. 触发 C 之后：内存索引原型，测字节/行和 B-I6 的各项延迟。
6. 触发 D 之后：SQLCipher 原型，测 6.2 列出的各项。

## 12. 来源

- 代码：参考 worktree `crates/prisena-core/src/workspace_browser/{policy,browser,projection,reconcile,settle,delivery,wire,contract}.rs` 和 `driver/{local,s3,hdfs,sftp,ftp}/`；`src/workbench/useStorageBrowser.ts`；`src/components/explorer/storageBrowserRows.ts`；`src/i18n/en.ts`；`crates/prisena-credential-vault/src/database.rs`；`crates/prisena-format-plugin-host/src/scratch_directory.rs`；`scripts/check-host-graph.sh`。
- SQLCipher 4.19.0 源码：pin 的 `prisena/rusqlite@c78cf9e` 中的 `libsqlite3-sys/sqlcipher/sqlite3.c`，本机 Cargo git checkout。
- 决策与文档：
  - ADR-0152、ADR-0216、ADR-0235（`QuotaIndex` 为预留形状，磁盘属于 D9，不用于 HDFS）、ADR-0238（D8）、ADR-0239、ADR-0240；
  - `docs/ARCHITECTURE.md` 的 Storage Browser 一节（Local、S3、HDFS、SFTP、FTP 各子节）与安全一节；
  - `docs/HDFS_REMOTE_READING.md`、`docs/CREDENTIAL_VAULT.md`、`CONTEXT.md`；
  - `docs/research/storage-browser-sftp-driver-verification-20261029.md`、`spikes/storage-browser-ftp/README.md`；
  - map #912（只读，2026-10-31：没有超大目录需求的记录）。
