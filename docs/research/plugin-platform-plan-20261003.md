# 插件平台改进计划，2026-10-03

仓库所有者在 2026-10-03 审阅插件架构分析后要求：除 CI 外，其余改进按阶段实施，
每个阶段单独提交 PR 并合入 `main`。基线为 `a486173cc55fb1fcea2fa35aa3a6d1737555f49b`。
本文是执行台账：记录范围、完成条件和各阶段状态，不是原生验收记录。
阶段开始时补充该阶段的设计说明，合入后回填 PR 与提交。

## 原则

- 保留现有方向：仓库内可信插件、静态组合、一个 Worker 二进制、每插件一个进程，
  以 Inspection Document 和 `TableProvider` 作为两个主要扩展面
  （[ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)）。
- 每个阶段一个或几个可独立合入的 PR，squash 合入后再开下一阶段。
- 不新增 CI workflow、预推送钩子或 integration-test target（所有者 2026-10-03 确认当前不需要 CI）。
  新覆盖按现有惯例写成 crate 内单元测试；需要真实进程的测试默认 `#[ignore]`，由文档给出运行命令。
- 文档与代码同一 PR 更新。只有不可逆的跨层契约或安全边界才新增 ADR；取代旧决定时保留旧正文，只加状态说明。
- 执行者无法操作桌面 UI。每个 PR 都会写明“未做原生 GUI（WKWebView）验收”；
  需要时由所有者按 [Local Acceptance](../LOCAL_ACCEPTANCE.md) 补做。自动化证据以第 1 阶段的真实进程冒烟为主。

## 依据

| 问题 | 证据 |
| --- | --- |
| 一个 Function 要写多遍 | `plugin.json`、`contribution()` 的 `function(...)` 与 `operation(...)`、`execute()` 按字符串分发、conformance fixture；两张 `requires` 图只在 Worker 的 `catalog.rs` 内做环检测，Host 与前端都不读取 |
| 会话与源读取各插件自写 | `csv_adapter.rs` 去掉测试约 1,150 行，自管会话表、修订号守卫、分块读取；`parquet_source.rs` 750 行；会话路由在运行时、`AdapterSet`、各适配器共三份，而每个进程只装配一个 adapter |
| S3 传输挂在 Parquet 名下 | `remote_store.rs` 注释称“各适配器共享”，但只在 `plugin-parquet` feature 下编译 |
| 共享层含 Parquet 词汇 | `document.rs` 的 `BlockTone`/`ColumnTone`；`quick_look.rs` 的 `ParquetRowGroup` 等；`OpenBudgetPolicy{parquet, csv}`；Host 的 Parquet pushdown 设置；`src/components/quicklook/`（4,939 行，仅 Parquet 引用）与全局加载的 `quick-look.css`；`documentIcons.ts` 的 `DocumentLevel` |
| 识别必须有扩展名 | `recognition.rs` 先比较扩展名；“打开文件…”同样经过识别。无扩展名的 Parquet（如 Hive 的 `000000_0`）无法打开 |
| custom block 无降级内容 | 无渲染器时只显示占位提示 |
| SQL 补全反推展示树 | `parquet.ts` 的 `schemaLeafPaths` 从 Schema 页 treeTable 第一列拼列名 |
| 路径 TOCTOU 是发布阻断项 | [SECURITY.md](../../SECURITY.md#known-limitations)：路径式包含与修订号检查存在竞争 |
| Job 观察依赖轮询 | Host 每 150 ms `PollJobs`，Worker 不推送；[探针](plugin-runtime-probes-20261002.md)测得完成观察延迟中位数约 106 ms；去重、水位、uncertain dispatch、收据缓存、超时恢复的非测试代码约 3.1k 行 |

## 与 2026-10-02 评估的关系

- 采纳[评估](plugin-architecture-assessment-20261002.md)的总体判断（不重写插件系统、保留静态组合）
  和 §4 的真实进程冒烟。
- 评估 §10 建议推迟通用 Document 词汇。所有者本次要求处理，因此第 6 阶段执行，约束是：
  Parquet 的颜色与图标映射保持不变；只开放插件声明的层级，映射到固定色板槽位，不开放任意 CSS。
- 评估 §3 的结果所有权已由 #556（ADR-0163）落地。第 9 阶段重写 Job 流转时保留“领取后归 Workbench”的语义。

## 阶段

| 阶段 | 范围 | 完成条件 | 状态 |
| --- | --- | --- | --- |
| 1 | 真实 Worker 进程本地冒烟 | 默认 ignore 的测试经真实 supervision 启动构建出的 `prisena-default-worker`：describe、Hello、Open demo Parquet、投影、Preview、Query、领取、关闭并回收进程组；进程被杀后 epoch 失效、Session 标记丢失。命令写入 PLUGINS.md | 已合入 [#563](https://github.com/prisena/prisena/pull/563)，`cc1e0e76` |
| 2 | 识别与文档小修 | `plugin.json` 可选声明“无扩展名文件按魔数识别”（Parquet 开启；远程 listing 不变）；custom block 可带 `fallback` 普通 blocks；Open 结果携带 `data` 表的列（含嵌套路径），通用补全与默认 SQL 使用它，删除 `schemaLeafPaths`；删除无调用方代码 | 2a 已合入 [#564](https://github.com/prisena/prisena/pull/564)，`10318de1`；2b 已合入 [#565](https://github.com/prisena/prisena/pull/565)，`6800e162`。计划外修复：逻辑类型标签 [#566](https://github.com/prisena/prisena/pull/566)，`baad870b` |
| 3 | Worker SDK 服务 | `SessionStore` 统一托管会话表、准入与 owner 释放，删除 `AdapterSet` 会话路由；S3 传输解绑为共享的 `remote` feature（CSV 仍不开放远程，产品范围不变）。本地源读取的统一接口移到第 8 阶段，见下文 | 已合入 [#567](https://github.com/prisena/prisena/pull/567)，`7c38c305` |
| 4 | 类型化插件声明 | `plugin.json` 每个 Function 声明 class 与授权；生成器产出每插件 Rust trait、分发和 catalog；删除无消费者的 `requires` 图；operation key 由生成器推导；评估 Query 声明里可由 formatId 推导的 profile 字段 | 4a 已合入 [#568](https://github.com/prisena/prisena/pull/568)，`0d259d38`；4b 已合入 [#569](https://github.com/prisena/prisena/pull/569)，`46d4ba29` |
| 5 | 插件自包含目录 | 新建 SDK crate；`plugins/formats/<id>/` 下放独立 native crate（只依赖 SDK）、前端模块、Generator 选项和插件专属 i18n；Quick Look 的 Rust 类型、组件、CSS 与 i18n 迁入 Parquet 插件；import 门禁按插件目录检查 | 5a 已合入 [#570](https://github.com/prisena/prisena/pull/570)，`d1720b28`；5b 已合入 [#571](https://github.com/prisena/prisena/pull/571)，`c3d5a03c`；5c 已合入 [#572](https://github.com/prisena/prisena/pull/572)，`f2c48ee8`；5d 已合入 [#573](https://github.com/prisena/prisena/pull/573)，`d2ad9498` |
| 6 | 共享层去 Parquet 词汇 | 层级由 `plugin.json` 声明，Document 引用层级而不是固定枚举；Workbench 按声明顺序映射到固定色板槽位，Parquet 颜色不变；Open 预算与 Query 引擎设置改为插件声明，Settings 按描述符渲染 | 6a 已合入 [#574](https://github.com/prisena/prisena/pull/574)，`9160f8a7`；6b 已合入 [#575](https://github.com/prisena/prisena/pull/575)，`0bcaa532`；6c 已合入 [#576](https://github.com/prisena/prisena/pull/576)，`7b6fa203` |
| 7 | 元数据即 SQL 表 | `table_provider` 扩展为多表；Parquet 额外注册零 I/O 的 `row_groups`、`column_chunks` 等；补全与 Run 呈现识别多表；只读守卫不变 | 已合入 [#577](https://github.com/prisena/prisena/pull/577)，`05527c67` |
| 8 | 描述符化源授权与解析加固 | 运行时提供统一的源读取接口（修订号、受检范围读取、取消与截止），本地实现基于 Host 经 `SCM_RIGHTS` 传来的 fd，修订号取同一 fd 的 `fstat`；生成输出使用目录 fd；评估并实施 Worker 的 macOS 沙箱；对 Open 与 Page 明细加种子变异测试；新 ADR | 8a 已合入 [#578](https://github.com/prisena/prisena/pull/578)，`cf871940`；8b 已合入 [#579](https://github.com/prisena/prisena/pull/579)，`b1b6c481`；8c 已合入 [#580](https://github.com/prisena/prisena/pull/580)，`accf0a6d`；8d 已合入 [#581](https://github.com/prisena/prisena/pull/581)，`59579f05` |
| 9 | Job 协议流式化 | 每 Job 一条双向流，推送进度、凭据请求与终态；先与 `PollJobs` 并存并测量，再切换；删除不再需要的轮询、账本、水位、uncertain dispatch 与收据缓存；新 ADR 取代 ADR-0142 相应部分、ADR-0162 与 ADR-0163 的传输部分 | 9a 已合入 [#582](https://github.com/prisena/prisena/pull/582)，`46826b94`；9b 已合入 [#583](https://github.com/prisena/prisena/pull/583)，`f2c769a5`；9c-1 已合入 [#584](https://github.com/prisena/prisena/pull/584)，`02da450d`；9c-2 已合入 [#585](https://github.com/prisena/prisena/pull/585)，`2e0dc381`；9c-3 已合入 [#586](https://github.com/prisena/prisena/pull/586)，`70b37fe6` |

九个阶段已于 2026-10-04 全部合入（#563–#586）。原生 GUI（WKWebView）验收已于同日在隔离 app 中补做并通过，
见[验收记录](plugin-platform-native-acceptance-20261004.md)；远程、多窗口、主题与 release 包不在其内。
仍待所有者处理：是否向上游报告第 8 阶段的 panic。三处已复现，
其中两处在 parquet/arrow 60.0.0 已修复，见 [#588](https://github.com/prisena/prisena/issues/588)。

## 第 1 阶段：真实进程冒烟

- 位置：`crates/prisena-default-worker/src/host_query_tests/spawned_worker.rs`。复用 `HostedPlugin` 的读写辅助，
  只把构造路径换成 `describe_worker_binary` → `FormatCapabilitySupervisor` → `ReadyWorker` → `FormatWorkerRegistry`，
  与 `src-tauri` 的派发路径相同。
- 杀进程：用 `proc_listchildpids` 和 `proc_pidpath` 找到测试进程唯一的 Worker 子进程，不为测试新增生产 API；
  两条测试用一个互斥锁串行执行。
- 不覆盖：Tauri Job watch 与 Channel、WKWebView、多 Window 同时首次启动。

## 第 3 阶段：Worker SDK 服务

- `session_store.rs` 的 `SessionStore<S>` 接管 CSV 与 Parquet 各自的会话表、准入预留、owner 检查和两类释放，
  适配器只保留本格式要留存的事实。失败码不变（`unknownSession`、`sessionOwnerMismatch`、`duplicateSession`）。
- 每个 Worker 进程只装配一个适配器，原 `AdapterSet` 的会话路由表和 `sessionOperationMismatch` 检查没有可区分的情形，
  改为 `AssembledAdapter`：按声明找操作，引擎操作交给共享 Query 执行器，其余直接委托。
- S3 传输 `remote_store.rs` 改由 `remote` support feature 编译，`plugin-parquet` 显式启用它。
- 调整：原计划在这里统一本地源读取（修订号守卫、分块读取）。第 8 阶段会把本地读取改为 Host 传入的 fd，
  修订号改用 `fstat`，按路径的守卫会整体替换。现在先抽象路径版本等于做两次，因此这部分并入第 8 阶段。
  测试适配器（`test_adapter.rs`）有自己的预算规则，保持不变。

## 第 4 阶段：类型化插件声明

- 4a 删除了 Function 与 operation 的 `requires` 图：只有 Worker 的 `catalog.rs` 做环检测，没有消费者。
- 4b 把声明升到 `prisena-format-plugin-source-v4`。`functions` 从数组改为“Function id → class”的对象；
  新增插件级 `sources`（`localFile`、`localDirectory`、`remote`）。
- 授权不逐个 Function 声明，而是由 class 和 `sources` 推导：Open、live read、Query 需要 `sources`，
  generation 需要输出事务，projection 与 control 不需要。两个插件现有的授权都符合这条规则，
  逐个声明只会制造不一致的机会。
- 生成器为每个插件产出 `<Plugin>Functions` trait（每个 Function 一个方法，签名由 class 决定；
  `recognize` 由 Host 识别，没有方法）和包装器 `<Plugin>Plugin`。包装器从声明推导 catalog，
  并按 `<function>.v1` 分发。适配器不再手写 operation key、class、授权和 `contribution()`。
- Query 声明评估结论：editor profile 与 settings、evidence 一样由 formatId 推导
  （`editor.datafusion.<format>.v1`），插件无需声明任何 profile。
- 验证：三种 feature 组合下，Worker `--describe` 输出与改造前逐字节一致。

## 第 5 阶段：插件自包含目录

拆成四个 PR：5a 原生部分，5b 前端与 Generator 选项，5c 插件专属 i18n 与前端 Quick Look，
5d Quick Look 的 Rust 契约。i18n 从 5b 挪到 5c：Parquet 专属文案大多是 Quick Look 的，
跟随 Quick Look 一起迁移，目录式文案合并只设计一次。Rust 契约单列 5d：
它牵动 schema 生成和共享的 wire 类型，与前端迁移互不依赖。

- 5a 新建 `crates/prisena-plugin-sdk`，内容是插件适配器原先从 Worker 借用的部分：
  `adapter`（`DefaultFormatAdapter`、Query 表）、`catalog`（贡献类型）、`plugin`（声明事实、`PluginSessions`）、
  `plugin_support`、`document_support`、`tabular_frame`、`session_store`、`session_admission`，
  以及 `remote` feature 下的 `remote_store`。
  测试辅助（`document_support::drawn`、`tabular_frame::decode_frame`）放在 `test-support` feature 下。
- Worker 只保留装配、catalog 校验、按 feature 收窄 Function（`compiled_functions` 依赖 Worker 自己的
  `query`/`generate` feature，所以不能进 SDK）、Query 执行器、生命周期测试适配器和 Host 端到端测试。
- 每个插件的适配器是 `plugins/formats/<id>/native` 下的独立 crate `prisena-plugin-<id>`。
  它依赖 SDK 和自己的叶子 crate，不依赖 Worker。“只依赖 SDK”按这个含义执行：
  契约、运行时和模型类型直接从各自的 crate 引用，不经 SDK 再导出。
- 声明升到 v5：`native` 只写适配器结构体名，crate 位置固定。生成器为每个 crate 写
  `declaration.generated.rs`（`MANIFEST`、trait、包装器、`create`），并校验包名、
  结构体和 `#[path]` 引入。Worker 的生成表只列 `MANIFEST` 与 `create`。
- Worker 的 `plugin-<id>` 只启用对应 crate；`generate` 以 `prisena-plugin-<id>?/generate` 传给插件。
  原 Worker 的 `remote` feature 移到 SDK。
- `default-worker:check` 增加 SDK 与各插件 crate 的测试和严格 Clippy（有无 feature 各一遍）。
- 验证：三种 feature 组合下，Worker `--describe` 输出与 4b 之前逐字节一致。
- 5b 把 Parquet 的前端模块、Quick Look 渲染器和 Generator 选项移到 `plugins/formats/parquet/frontend/`、`generator/`。
  声明升到 v6，入口相对插件目录书写。
- import 门禁改为按目录判定归属。插件源码只能引用本目录、自己的 `src/components/<id>/`、公共契约和共享展示目录，
  不得引用其他插件目录或 `src/formats/` 的框架内部模块。反方向上，`src/` 只有生成的注册文件可以引用插件目录。
  打包检查新增断言：未选中插件目录里的任何模块都不进 bundle。
- 5c 把 Quick Look 的组件与样式移到 `plugins/formats/parquet/frontend/quicklook/`，由组件自己引入样式。
  热力色阶 token 和 `.quick-look-block` 规则随之迁移。
  - 层叠顺序分析：后续样式表没有与 Quick Look 选择器相同的元素规则，移到应用样式表之后不改变优先级。
  - 验证：csv-only 构建的 CSS 与 JS 不含任何 Quick Look 内容。
- 插件可在 v7 声明里用 `messages` 指向 `i18n/en.ts`。生成的 `src/i18n/plugins.generated.ts`：
  - 把所有插件的 key 并入 `MessageKey`；
  - 运行时只合并已选插件的文案；
  - 用 `Disjoint<Shared<…>>` 让任何两份目录共享 key 时编译失败。已用重复 key 验证会报错。
- Parquet 的 185 个 key 移入：Open 标签、写入选项与全部 Quick Look 文案。
  Query 设置相关的 `settings.queryEngine.parquetPushdown*` 留给第 6 阶段的设置描述符。
- 5d 把 Quick Look 的 Rust 契约（种子、请求、账目和组装规则，原 `prisena-model` 的 `quick_look.rs`）
  移到 Parquet 插件新增的 `plugins/formats/parquet/wire/`（包名 `prisena-plugin-parquet-wire`）。
  - 调整：原打算并入 `prisena-parquet`。但 schema 导出（`prisena-schemas`）按设计不编译引擎和格式，
    `prisena-parquet` 却依赖 DataFusion。所以契约单独成为一个不含引擎的 crate，放在插件目录里。
  - `prisena-parquet` 的投影、插件 native crate 和 schema 导出都直接引用这个 crate，
    `prisena_parquet::quick_look` 不再转导出契约类型。
  - 插件目录新增可选部分 `wire/`，生成器校验它的包名是 `prisena-plugin-<id>-wire`。
  - `format-host:check` 新增对 schema 导出依赖图的检查：除 Host 的包外，只允许各插件的 wire crate。
    临时让导出依赖 `prisena-parquet` 时，检查报出 94 条违规。
  - 生成的 TS 类型仍集中在 `src/generated/wire/`，没有按插件拆分：拆分后没有新的消费者。
    只选 CSV 的构建产物里没有任何 Quick Look 校验器或文案。
  - 验证：schema 与校验器的结构不变。唯一变化是 `QuickLookSubject` 删去了一句描述，
    那句说各格式的 subject 集中在共享 crate 声明，迁移后已不成立。

## 第 6 阶段：共享层去 Parquet 词汇

三部分互不依赖，拆成三个 PR：6a Open 预算，6b Query 引擎设置，6c 层级与色板。

- 6a 把 `ParquetOpenBudget`、`CsvOpenBudget` 从 `prisena-model` 移到各自的叶子 crate
  （`prisena_parquet`、`prisena_csv`），连同默认值和测试。共享的 `OpenBudgetPolicy` 只保留跨格式的 `common`、`process`。
  - “插件声明”的落法：这些上限不是设置项，Host 与前端都不读取，只有插件自己的捕获代码和
    `resolve_open_budget` 使用。所以它们由插件的 Rust 类型声明，不进 `plugin.json`。
  - 跨层检查：原先 `OpenBudgetPolicy::validate` 检查格式上限不超过 Session 预算，但运行时从不调用它；
    实际起作用的是各适配器把主体上限收窄到 Session 预算。各 crate 的测试改为检查默认上限为正、彼此一致、不超出共享默认值。
  - schema 版本保持 2，与此前移除格式时的做法一致：仍带 `parquet`、`csv` 段的旧文档照样解码，多余段被忽略。
  - 发现：共享策略中，运行时只有 Parquet 适配器读取 `common.metadataSourceReadBytes`。
    其余字段和 `prisena-core` 的 `open_budget_policy` 只在测试里使用。本次不动，留待决定是否删除。
- 6b 把 Parquet 的 filter pushdown 改为插件声明的 Query 开关。声明升到 v8，新增 `querySettings`：
  每项是一个布尔开关，含 key、默认值、文案 key 和它要设置的 DataFusion 配置项。
  - 链路：生成器把声明写进前端 manifest 和 Rust `MANIFEST`。
    SDK 在引擎自有的四项设置之后追加插件的描述符；Worker 执行器按声明的配置项逐一赋值。
    Settings 从声明生成条目，文案移入插件 i18n。
  - 持久化不变：值仍存在 `queryEngine.parquetPushdownFilters`，同一份设置文档逐字节读写如前。
    Host core 不再有 Parquet 字段，只按 key 存开关；本构建不描述的插件的开关原样保留，只检查类型。
  - 校验：Tauri 层按已描述插件的 Query 声明校验 key，并把等于默认值的赋值规范为“不存”。
    冻结 Query 设置时，取存储值，没有则取声明默认值。
  - Host API 的 `setParquetPushdownFilters` 换成 `setPluginQuerySetting {key, value}`；
    视图的 `queryEngine.parquetPushdownFilters` 换成 `pluginSettings`（只含已存的开关）。
  - CSV 的 Query 声明不再带 Parquet 开关；Parquet 的 `--describe` 不变。
- 6c 让插件声明自己的结构层级。声明升到 v9，新增 `levels`：按色板槽位顺序列出层级，
  每个层级给出 id 和代表它的图标。Parquet 依次声明 `rowGroup`、`columnChunk`、`page`。
  - Document：`BlockTone` 去掉三个 Parquet 层级（没有插件使用）；`ColumnTone` 只留 metadata/encoded/derived；
    表格列改用 `level` 字段写层级 id，tone 与 level 二选一。SDK 的测试辅助会检查文档用到的层级都已声明。
  - Workbench：各插件的 `open.icon` 画作 file；声明层级的图标与 id 按位置映射到 `level-1` … `level-4`。
    共享代码里只剩通用层级（file、data、data file、schema、文档页）。
    各表面的样式类从 `is-row-group` / `is-column(-chunk)` 改为 `is-level-<n>`，每个表面都有四个槽位。
  - 颜色：槽位 1–3 取原 Row Group、Column Chunk、Page 的色值，槽位 4 取原 manifest 绿色；
    测试锁定这些色值，Parquet 外观不变。
  - 去掉共享代码中的 Parquet 特例：Page 行偏移注释列（`range` 图标）原先在共享代码里写死为 Page 色，
    现在由 Parquet 的 page 层级声明这个图标。
  - 生成器保证跨插件时同一 id 或图标只占一个槽位，且不会是任何插件的 target 图标。
  - Browser Mock 录制已重新录制：25 个文件只有 `"tone"` 改为 `"level"`；两个 Query Run 录制只有计时差异，保留原文件。

## 第 7 阶段：元数据即 SQL 表

- SDK：`QueryTable` 新增 `metadata`，即注册在 `data` 旁边的表（`MetadataTable`：名字与 provider）。
  `RetainedTable` 用 schema 和一个闭包构造，只在计划扫描该表时构建一次 batch，
  并按 Query 的 batch size 切片读取。不读这张表的 Query 不付任何代价。
- 执行器：按顺序注册 `data` 和元数据表。表名须是小写 SQL 标识符（`[a-z][a-z0-9_]*`，至多 64 字节），
  不得为 `data`，不得重复，至多 16 张；否则在规划前以 `queryTableInvalid` 拒绝。
  只读守卫不变：测试确认对元数据表的 INSERT、DELETE、DROP、CREATE VIEW 同样在规划阶段被拒，且被拒的语句不会构建表。
- Parquet 注册 `row_groups`、`column_chunks`、`pages`（`prisena_parquet::metadata_tables`），
  每行对应一个保留的 Row Group、Column Chunk 或 Page。列给出 Inspection 页面上的读数，
  footer 或 Page 头未声明的读数为 `NULL`。
- 零 I/O 的含义：这些表本身不读源文件。Query Job 的源绑定和执行后的修订号校验保持不变。
  因此文件在 Open 之后变了，只查元数据表的语句也会照常报 `sourceChanged`。
  改成跳过校验会改变守卫语义，本阶段不做。
- Open 结果新增 `queryTables`（表名及列名）。插件用 `document_support::query_tables` 从注册时
  使用的同一组表生成它，Open 声明的表与 Query 注册的表不会分叉。
- 补全：CodeMirror 的 schema 包含所有表。未限定的列按草稿 `FROM`/`JOIN` 后唯一读到的 Session 表补全；
  读多张或一张都没读时，回到 `data`。
  Query 编辑器在 `data` 绑定下列出这些表。
- Run 呈现：Run 头新增 `tables`，列出语句计划实际读取的 Session 表（含子查询），
  顺序为先 `data`、再按注册顺序。只读 `information_schema` 时为空。
  Run 的上下文栏显示“Tables read”。
- 不新增 ADR：只读守卫、Revision 绑定与 Run 所有权都不变，多表是 Query 契约在同一安全边界内的扩展。
- 验证：
  - 端到端一致性测试经真实 adapter/runtime/Host 路径确认：Open 声明三张表，每张都可查询；
    `SUM(num_rows)` 等于 `data` 的行数，`pages` 与 `column_chunks` 能 JOIN。
  - 真实进程冒烟新增 `SELECT COUNT(*) FROM row_groups`（12 行，Run 头 `tables` 为 `["row_groups"]`）。
  - Browser Mock 录制已重新录制：Parquet Open 只多了 `queryTables`，两个 Query Run 录制多了 `tables`。

## 第 8 阶段：描述符化源授权与解析加固

拆成四个 PR：
- 8a 种子变异测试，以及它暴露的解码器 panic 的隔离；
- 8b 本地源改为描述符：Host 经 `SCM_RIGHTS` 交付 fd，Worker 不再按路径打开源文件，修订号取同一 fd 的 `fstat`；
  运行时提供统一的源读取接口；新 ADR；
- 8c 生成输出改用目录 fd；
- 8d 评估并实施 Worker 的 macOS 沙箱。

8a 与其余三项互不依赖，先合入。8d 依赖 8b、8c：Worker 不再按路径读写，沙箱才能拒绝文件系统访问。

- 8a 测试做法：用 SplitMix64 由种子确定性地变异 tracked fixture，一个种子对应一个变异体，失败可原样复现。
  每个变异体在独立线程里运行，并有时间上限；panic 和超时都按种子报告。
  - 变异方式：位翻转、随机字节段、边界整数（0、`u32::MAX` 等）、varint 续位串、清零、复制和删除片段。
    Parquet 的变异集中在 footer 和 Page 头，CSV 的变异插入引号、分隔符、行尾、BOM 和非法 UTF-8。
  - 覆盖：Parquet Open（本地文件和随机读取两条路径，以及打开后的全部保留投影、元数据表和 Quick Look）、
    Page 明细、Preview；CSV Open（直到文档和 Schema 页通过自身校验）。
    为此把 CSV Open 的解析与推断抽成 `parse_csv`，`open()` 的行为不变。
  - 默认每个测试 256 或 512 个种子；用 `PRISENA_MUTATION_CASES=10000`（CSV 20000）手动跑过，全部通过。
- 发现：parquet-rs 与 arrow-rs 对部分畸形字节用断言而不是返回错误，共三处 panic：
  - Preview 种子 238：字典索引位宽超过值类型（`bit_util.rs`）；
  - Page 明细种子 704：RLE 游程宽度超过值类型（`rle.rs`）；
  - 本地 Open 种子 2001：内嵌 Arrow schema 含未知类型（arrow-ipc `convert.rs`）。
- 处理：
  - `prisena-parquet` 新增 `contained.rs`，所有解码源字节的公开入口都在其中运行，
    把 panic 转为该次读取的失败（`previewFailed`、`pageIntrospectionFailed`、`parquetCaptureFailed`），
    不再是 `adapterPanic`。
  - Query 执行器同样隔离引擎 panic，结果为 `queryExecutionFailed`。
  - 三个种子写进各自测试的常驻列表，任何种子数下都会覆盖。
  - 没有向上游提 issue；是否上报由所有者决定。
- 不覆盖：分配失败、栈溢出这类 abort 仍会结束 Worker 进程；这不是覆盖率引导的模糊测试。

8b 做法（[ADR-0165](../decisions/0165-deliver-local-sources-to-workers-as-opened-descriptors.md)，部分取代 ADR-0140 的本地委托）：
- Host 打开源：每个本地 Open，Host 从 `/` 逐级 `openat` 规范路径（`O_NOFOLLOW`；目录加 `O_DIRECTORY`，
  文件加 `O_NONBLOCK`）并核对类型。路径上出现链接就失败（`invalidAuthority`/`local-source`）。
- 描述符通道：Worker 多继承一个 `AF_UNIX` `SOCK_DGRAM`（fd 201，`--descriptor-fd`）。
  每个报文的字节只有 32 位十六进制票据（16 字节随机数），附带恰好一个 `SCM_RIGHTS`。
  - Host 先发报文再提交 Job；授权里的 `descriptor_ticket` 指名它，路径只作显示。
  - Worker 解码授权时非阻塞取走，最多暂存 64 个未领取的描述符。
  - 缺票据、票据未知、类型不符都拒绝。重复提交在解码授权之前按 sequence 去重，票据不会被领取两次。
- 读取：
  - 授权在 Session 生命周期内持有描述符；表成员在根目录描述符下逐级 `openat`，不跟随链接。
  - 所有读取都是定位读，不移动共享偏移。
  - 修订号是同一描述符的 `fstat`（设备、inode、大小、修改时间）。路径被替换不影响 Session；
    原对象被就地修改，下次读取报 `sourceChanged`；Open Latest 重新打开路径。
- 统一的本地读取接口：SDK 新增 `local_source::LocalSource`。
  - 提供修订号核对、带取消与截止的 Open 捕获、受检范围读取、独立偏移的 reader，
    以及在本次 Query 的运行时里注册单对象只读 object store，供 DataFusion 的文件源扫描。
  - CSV 的 Open、Preview、Query 全部改用它；Query 改为 DataFusion 的 CSV 源，不再用按路径的 `ListingTable`。
  - `prisena-parquet` 接收已打开的描述符，与 SDK 共用 `prisena-model` 的 `FileWitness`；
    Open 收尾不再按路径 stat。
- 协议升到 `prisena-worker-protocol-v3`，proto 描述符哈希重新固定（protoc 33.4）。
- 调整：
  - 接口放在 SDK 而不是运行时 crate：它要用 DataFusion 与 object_store，运行时不依赖引擎。
  - 远程读取的预算与条件读取仍在 Parquet 插件里：CSV 不读远程，抽到 SDK 只有一个使用者。
  - workspace 的 `object_store` 不再默认开 `aws`，改由 SDK 的 `remote` feature 打开。
- 验证：真实进程冒烟新增一步，另一个文件重命名覆盖已打开的路径后，Query 仍读原文件；
  CSV 有同样语义的 Query 测试，SDK 有五个测试。
- 不覆盖：Host 的 Workspace 列目录仍按路径；生成输出仍按路径写（8c）；
  这不是沙箱，Worker 仍可自行按路径打开文件（8d）。

8c 做法（[ADR-0166](../decisions/0166-deliver-generation-output-parents-as-opened-descriptors.md)，部分取代 ADR-0146 的路径部分）：
- Host 把为该 Window 输出授权一直持有的父目录描述符，经同一条描述符通道交付；
  `DelegatedOutputAuthority.descriptor_ticket` 指名它，规范路径只作显示。
- Worker 解码 Generate Job 时领取它，`fstat` 的设备号与 inode 必须等于授权里的值，否则 `destinationChanged`。
  缺票据是 `InvalidArgument`，票据未知是 `FailedPrecondition`。
- 全部相对描述符：`mkdirat` 建 0700 隐藏暂存目录，`fstatat` 检查目标名不存在，
  `renameat` 不覆盖地发布，清理沿用按身份校验的遍历。
- 写入器拿到 `GenerationStaging` 而不是路径：`directory()`、`create_file`（补建父目录、独占创建、不跟随链接）、
  `open_file`（回读）。Parquet 写入器用 `mkdirat`/`openat` 建文件，回读也经暂存目录；
  输出校验从暂存目录描述符逐级走，不跟随链接。
- 行为变化：生成过程中所选目录被移走，输出落在移走后的目录里；Host 按路径建立绑定时找不到输出，
  结果显示但不提供 Open 与 Reveal。以前 Worker 会拒绝发布。
- 调整：票据字段并入尚未发布的 protocol v3，不再升版本；proto 描述符哈希重新固定，构建标识随之变化，
  不同提交的 Host 与 Worker 仍会被拒绝配对。
- 验证：真实进程冒烟新增生成一步（经真实子进程写出 region.parquet，父目录里只多出这一个子目录）；
  运行时新增测试：暂存目录内建文件不跟随链接、交付的目录与授权不符被拒、父目录被移走后输出写进原目录。
- 不覆盖：Host 之后按路径绑定、打开和在 Finder 显示输出；Seatbelt 对描述符下的创建仍按目录路径检查，
  所以沙箱（8d）要为输出目录另行放行。

8d 做法（[ADR-0167](../decisions/0167-confine-each-worker-process-with-a-seatbelt-profile.md)）：
- 评估：App Sandbox 需要签名、entitlements、容器，以及为每个用户文件准备安全书签，开发构建代价高。
  8b、8c 之后 Worker 已不按路径访问文件，用 Seatbelt 配置文件就足以约束它。改用 `sandbox_init` 自我约束，
  不需要签名。
- Worker 校验完 4 个继承描述符后、读启动请求前进入配置文件；进入失败就退出（`confinementUnavailable`）。
- 配置文件：默认拒绝，导入 Apple 的 `system.sb`，允许给自己发信号、读 sysctl。
  文件只能读写两处：
  - 启动时建的私有临时目录（0700，Query 落盘用，正常停止时删除）；
  - 持有的沙箱扩展所指的路径。
  声明了远程读取的插件另外获得 `system-network`、任意地址的出站连接、mDNSResponder 套接字和 hosts 文件；
  只读本地的插件（如 CSV）连回环网络都不行。
- 生成写入：Host 为每个 Generate Job 签发只针对输出目录的读写沙箱扩展
  （`DelegatedOutputAuthority.sandbox_extension`）。Worker 解码授权时消费它，授权释放时一并释放；
  没有可用令牌就拒绝授权。扩展按路径授权，生成过程中目录被移走则写入失败、不发布。
- TLS：Worker 进入沙箱前读入系统 TLS 根证书，之后 S3 客户端只信任这一组；
  证书库的变化要等 Worker 下次启动才生效。
- 私有接口：`sandbox_init` 公开但已弃用；扩展的签发与消费是 `libsystem_sandbox` 导出的非公开接口，
  WebKit 用同一套机制。系统更新若改动，约束测试和真实进程冒烟会报出来。
- 验证：
  - 以本地配置约束测试进程：已持有的描述符可读；任何路径都不能打开、创建或列目录（包括主目录）；
    连回环也不行；持有扩展期间只能在授权目录内写，释放后不能；临时目录可写。
  - 远程配置：能连接、能解析 `localhost` 和公网域名，仍不能打开路径。
  - 预载根证书后，受约束进程经 S3 传输匿名访问 AWS 公共桶成功（需要联网，默认忽略）。
  - 真实进程冒烟：Open、Preview、Query、Generate、进程丢失与重试全部在沙箱内通过，退出后临时目录已删。
- 不覆盖：`system.sb` 允许的系统服务；远程插件能连接的主机不受限；Host 与 WebView 不受约束；
  解码器耗尽内存或 CPU。

## 第 9 阶段：Job 协议流式化

分三步，每步都单独合入，并跑真实进程冒烟：
- 9a：新增通道，与 `SubmitJob`/`PollJobs` 并存，测量；
- 9b：Host 改用通道；
- 9c：删除通道用不上的部分，判定收据缓存去留，并在旧 ADR 上注明被取代的部分。

调整：范围原写“每 Job 一条双向流”，改为每个连接一条有序通道，承载该连接上的全部 Job
（[ADR-0168](../decisions/0168-carry-each-connections-jobs-on-one-ordered-channel.md)）。原因：
- 控制通道只允许 16 条并发 HTTP/2 流，每条预留 64 KiB 缓冲；
- 一个 Worker 最多可挂 1,024 个未领取的 Job（`unclaimedResults` 上限）；
- 按 Job 开流，要么把流上限和缓冲预算放大约 64 倍，要么新 Job 和其后的普通控制调用排队等流；
- 一条通道还让同一连接的提交、取消、释放有了先后。9c 靠这个顺序去掉序号栅栏。

9a 做法：
- 协议：控制通道新增 `RunJobs(stream JobRequest) returns (stream JobEvent)`。
  - 请求编号递增，有 submit、credentials、cancel、acknowledge、discard、release 六种。
  - Worker 按请求顺序逐一应答（`JobAck`：接受的 `ControlAck`，或一元调用本会返回的状态）。
  - 两次应答之间，通道上每个 Job 的快照一变就推送。
  - 结果仍经 bulk 通道的 `FetchResult` 取回。
  - proto 描述符哈希重新固定，协议仍是未发布的 v3。
- Worker：
  - 提交逻辑拆成共用的准入核心，`SubmitJob` 与通道各自调用。
  - 通道 Job 没有提交身份：不去重，不记提交记录，不受序号栅栏约束，快照不带 `submission`。
  - 通道发出某 Job 的最后一个快照（结束且没有待领取的结果）之前，运行时不回收它。
  - release 与通道结束都按 owner 释放的语义放弃 Job：未结束的取消，可领取的结果丢弃，
    无人领取的 Session 随之释放。
  - 请求只能指名本通道提交的 Job；已回收的 Job 按一元调用的方式应答。
  - 每个连接同时只有一条通道；请求编号不递增则结束通道；调用上下文不符仍隔离 Worker。
  - 顺带补上几处状态变化后的通知：领取或丢弃结果、释放 Session 或 owner、应用准入策略之后。
    轮询不受影响，推送依赖它们。
- Host：
  - `WorkerConnection::submit_on_channel` 返回 `HostChannelJob`。句柄可以读最新快照、等待下一个，
    并发出凭据、取消、领取、丢弃和释放请求；句柄在 Job 结清前被丢弃，就释放该 Job。
  - 读线程按顺序匹配应答，并把快照分发给各 Job 的句柄。
  - 以下情况让连接失效：通道在连接存活时结束、Worker 乱序应答、汇报不属于通道的 Job、
    请求超过控制超时仍未应答。
  - 9a 期间 shell 的事件中心仍然轮询。
- 测量：`prisena-format-plugin-host` 的 `operation/job_channel/tests.rs` 探针，由 `scripts/probe-plugin-runtime.py --stages channel` 运行。
  条件：进程内、debug 构建，跑两轮，每轮 35 个本地 Open，各持续 10–260 ms；同一连接上一次走通道、一次按 150 ms 轮询。
  - 从适配器返回到 Host 看到结束：通道中位数 0.9–1.1 ms，所有样本都在 2 ms 内；轮询中位数 83–110 ms（1–157 ms）。
  - 每个 Job 从提交到丢弃结果的控制通道字节：通道中位数约 1,580，轮询约 1,890。
    轮询随时长增加：150 ms 以内约 1,865，160–260 ms 约 2,110。
- 验证：
  - Host 的 6 个端到端测试，跑真实 Worker 运行时：推送结果并在领取后结清；凭据与取消；
    丢弃句柄即释放（无人领取的 Session 一并释放）；被拒的提交不影响通道；
    `SubmitJob` 的 Job 不归通道；连接断开时通道随之结束。
  - Host 用假 Worker 测协议违规让连接失效：乱序应答、接受的提交缺 Job、未知 Job 的快照、
    带提交身份的快照、以 OK 状态拒绝、请求超时。
  - Worker 有通道协议测试（按序应答、编号回退结束通道、上下文不符隔离 Worker），
    运行时有通道 Job 测试（无提交身份、只听本通道、回收前保留）。
  - 真实进程冒烟新增一步：经通道在真实子进程上打开 demo Parquet，等推送的快照到结束，取回结果后在通道上丢弃并结清。

9b 做法：
- Workbench：
  - 每个 Job 都经通道提交，记录里持有通道句柄；最后一份记录被丢弃且 Job 尚未结清时，就释放该 Job。
  - 读取不再调用 `PollJobs`，直接取最近推送的快照，并补上 Host 自己的提交身份，
    所以校验、退休水位和发往前端的事件都不用改。
  - 取消、补凭据、领取和丢弃结果都走通道。
  - 只经提交查询得知的 Job 没有句柄，仍走一元调用；9c 删除这条路径。
- 语义变化：
  - 连接断开后，已结清的 Job 保留最终读数，未结清的读为丢失（与原来轮询失败一致）。
  - 同一个已准备的 Job 再次提交，返回已记录的 Job：Worker 不再去重。
  - 提交时 Worker 不应答会让连接失效，于是派发直接以 `workerEpochFailed` 失败，
    不再返回 `uncertain`。shell 不再把超时转成 `uncertain`。
- 事件中心：
  - 订阅连接的 `job_changes`，有推送就立即读取。
  - 仍保留至少每 150 ms 读一次的兜底；读通道 Job 不发起调用。
- 测量：沿用 shell 的探针 `runtime_probe_watch_observation_lag`，测从适配器返回到 WebView Channel 收到 `completed`。
  中位数 0.87 ms（0.2–2.0 ms，21 个样本）；原来轮询时约 106 ms。
- 验证：
  - core 新增测试：远程 Open 的凭据请求经推送到达，凭据应答经通道送回，Job 以 `credentialUnavailable` 失败。
  - 已有测试按新语义调整三处：断连后已结清的 Job 保留读数；重复提交返回已有 Job；
    对已知 Job 查询提交直接读本地。
  - 真实进程冒烟：Open、Preview、Query、Generate、进程丢失与重试，现在全部经通道。

9c 拆成三步：9c-1 Host 侧，9c-2 协议与 Worker，9c-3 前端。收据缓存保留：它服务前端重试领取或丢弃，与 Worker 无关。

9c-1 做法：
- Host 连接：
  - 删除提交账本（准入预检、对账、退休水位），删除一元的提交、查询、轮询、退休、取消、补凭据、领取与丢弃调用。
  - 准备好的 Job 只带 Host 自己的编号。释放 owner 与 Session 时不再带提交栅栏。
- Workbench：
  - 通道句柄成为 Job 记录的必备项。
  - 提交时把准备记录取出，同一个准备好的 Job 只提交一次。
  - 退休水位改为“结清即忘”：Job 结束且没有待领取的结果，或领取、丢弃之后，Window 就删掉它的记录；
    未领取的结果过了 `unclaimedResultSeconds` 也算结清。
  - 删除提交查询、观察超时恢复，以及取消、凭据、领取、丢弃的一元回退。
    提交前取消准备好的 Job，直接丢弃，不用在 Worker 上设栅栏。
- shell 事件中心：
  - 删除对 `uncertain` 派发的查询和 ADR-0162 的超时恢复（含看门狗），每次读取后忘掉已结清的 Job。
- 文档：ADR-0162 标注被 ADR-0168 取代；ADR-0163 标注退休已替换，所有权转移与收据缓存不变；ADR-0168 记录 9c-1。
- 测试：
  - 删除只针对超时恢复、`uncertain` 派发、提交查询和一元取消的测试。
  - 退休相关测试改写为：每个 Window 只忘自己已结清的 Job；未领取的结果到期后被忘；长会话中每个结清的 Job 都离开 Window。

9c-2 做法：
- 协议：
  - 控制通道删除 8 个一元 Job 调用：`SubmitJob`、`LookupSubmission`、`RetireSubmissions`、`PollJobs`、
    `SupplyCredentials`、`CancelJob`、`AcknowledgeResult`、`DiscardResult`，以及只有它们用的消息。
  - `SubmitJobRequest`、`CancelJobRequest` 与快照的 `submission` 字段，两种释放请求的 `submission_fence_through`，
    都改为保留编号；快照消息改名 `JobSnapshot`。描述符哈希重新固定。
- Worker：
  - 删除提交去重与信封摘要、退休水位、owner 与 Window 的序号栅栏、4,096 个标识的上限（`unretired_submissions`），
    以及收据对账窗口和只为它存在的 `result_transfer_allowance`。
  - Job 只能经通道提交。通道送出最后一个快照后，已结清的 Job 立即回收；之后再点名它，按未知 Job 应答。
  - 删除每次轮询 256 个 Job 的上限与整批回复的 64 KiB 裁剪；每个推送的快照仍单独受 64 KiB 约束。
- Host 与 core：提交结果只剩 Job 编号，不再带 disposition；释放请求不带栅栏。WebView 契约不变，留给 9c-3。
- 文档：ADR-0142 标注 Job 传输部分被 ADR-0168 取代；ADR-0168 记录 9c-2；插件指南、架构、安全说明与决策索引同步。
- 测试：
  - 删除去重、退休、收据对账、owner 栅栏范围、取消栅栏容量与轮询分页的测试。
  - 运行时测试改为经通道提交；新增断言：通道放手后，已领取结果的 Job 立即回收，之后的领取得到 `NotFound`。

9c-3 做法：
- WebView 契约：
  - 派发的回复只剩 Host Job 编号 `{jobId}`；拒绝仍是命令错误。删除 `accepted`、`duplicate`、`fenced`、`unspecified`、`uncertain`
    五种派发结果与提交序号；`submitted` 事件不再带序号；`failed` 与 `canceled` 必须带 `jobId`。
  - 删除 `cancel_format_submission` 命令与 `FormatSubmissionRequest`。前端随回复得知 Job，
    在此之前请求的取消，等 Host 报出 Job 后立即发出。
  - 确认值去掉 `retired`（只有提交退休会返回它）；proto 保留其编号，描述符哈希重新固定。
- Host 与 core：`submit_prepared` 直接返回 Host Job 编号；删除按提交号取消（`cancel_submission`）
  与 Job 记录里的提交序号；shell 事件中心的终态事件都带 Job。
- 前端：`runFormatJob` 不再处理 uncertain 与 fenced 派发；`onJob` 只给 Job 编号；Open 与 Generation 去掉按提交号取消。
- 文档：插件指南的派发与事件表、ADR-0168 记录 9c-3；CHANGELOG 记录第 9 阶段整体。
- 测试：删除 uncertain 派发测试；畸形事件流测试补上缺 `jobId` 的 `failed` 与 `canceled`；
  shell 派发回复测试改为只含 `jobId`；core 中“同一个准备好的 Job 只提交一次”移到 Generation 测试。

## 不做的事

- CI workflow 与预推送钩子（所有者确认）。
- 给 Document 中每个事实加语义 key：第 7 阶段的元数据表已提供稳定、机器可读的列名，没有消费者前不再扩展 Document。
- 多源 Query 的“查询 Worker”：只记录约束。一插件一进程使跨格式 JOIN 无法放进同一个 `SessionContext`，等多源 Query 立项时再设计。
- 协议版本区间协商、第三方插件、WASM、热替换。

## 每个 PR 的验证

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
bun run default-worker:check
bun run build && bun run test:frontend
bun run wire:check && bun run format-plugins:check
bun run plugin-imports:check && bun run frontend-selection:check
bun run marks:check && bun run format-host:check
git diff --check
```

第 1 阶段合入后，涉及 Host、Worker 或协议的 PR 另跑真实进程冒烟。
有前端可见改动时，尽量用 Browser Mock 做前后对照；做不到就在 PR 里写明。

## 风险

- 第 6 阶段改动配色映射，可能出现细微视觉差异。缓解：色值 token 不变，Browser Mock 对照，并由所有者补原生检查。
- 第 8 阶段的 App Sandbox 需要签名和 entitlements，开发构建要加 ad-hoc 签名步骤。若证实不可行或代价过高，
  记录结论，只交付 fd 传递和变异测试。
- 第 9 阶段改动的是已原生验收的代码。先并存、测量、再切换；每一步都有真实进程冒烟。
