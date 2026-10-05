# 插件平台后续计划，2026-10-04

仓库所有者在 2026-10-04 读完[插件架构复评](plugin-architecture-assessment-20261004.md)后要求：
“开始做吧，一个阶段一个 PR，和协同 agent 协作。”
本文是这一轮的执行台账，记录授权、基线、各阶段范围、完成条件和状态；它不是原生验收记录。
已完成的九个阶段另有[台账](plugin-platform-plan-20261003.md)，本文不改写它。

## 授权与基线

- 基线：`daa73e844f9a17e1c932bdf6d0fe8810a1b8a584`（#589）。
- 每个阶段一个 PR。所有者对插件平台计划的授权覆盖提交、推送、建 PR 与 squash 合入。
  本轮由 Orca Worker 实现，draft PR 经 Lead 复核后合入；合入后回填 PR 与提交。
- 依据：复评 §6 的实施次序、§7.2.3 的 Generation 方案和 §7.3 的收敛结论。

## 原则

- 保留静态组合、一个 Worker 二进制、每插件一个进程、Inspection Document、`TableProvider`，
  以及现有的只读与源 Revision 语义。
- 不新增 CI workflow、pre-push hook 或 integration-test target。新覆盖写成 crate 内单元测试；
  需要真实进程或测量的，写成默认 ignored 的测试，经现有探针脚本或文档中的命令运行。
- 不改依赖、锁文件、数据库/vault/锁策略或 canonical fixtures。
- 测量结论注明构建档与机器。debug 数字只用于定位；未测量的量级与可达性如实标为估算。
- 不制造默认产品方向。Query 默认并发与执行时限、跨 Window 公平策略等，
  只有在证据显示问题并经所有者决定后才改。
- 只有不可逆的跨层契约或安全边界才写新 ADR；修正已有大小契约的实现，更新 owning docs 与 `CHANGELOG.md`。
- 行为变更的原生验收按 [Local Acceptance](../LOCAL_ACCEPTANCE.md)；没做时在 PR 中写明，Browser Mock 不能代替。

## 阶段

| 阶段 | 范围 | 完成条件 | 状态 |
| --- | --- | --- | --- |
| 1 | 控制消息预算 | 结果摘要额度由 64 KiB 控制消息减去经测试证明的外层余量派生，Generation 与 Query envelope 共用；Generation 在 publication claim 前对候选摘要做真实序列化校验，超额为普通失败且不发布；Query 设置快照与 Submit 组合用真实 protobuf 编码测试，Host 在准备阶段把装不下的 Submit 拒为普通错误；G1–G6；owning docs 与 CHANGELOG | [#590](https://github.com/prisena/prisena/pull/590) 已合入（`318dc378`）；[原生验收](plugin-followup-phase1-native-acceptance-20261004.md) |
| 2 | 测量（只新增 ignored 测试） | 元数据表 `build()` 的耗时、数组字节和实测 scan/build 次数：代表规模与接近可保留上限的规模各一组，debug 与优化构建各一组。通道的 Ack/cancel 尾延迟、`pending`/`requests` 峰值、分开计时的等锁与锁内耗时、JobEventHub 凭据串行、跨 Window 等待。结果写入带日期的研究记录；不改生产行为 | [#591](https://github.com/prisena/prisena/pull/591) 已合入（`9b6afb32`）；[测量记录](plugin-followup-runtime-measurements-20261004.md) |
| 3 | 按证据取舍 | 依第 2 阶段的数字逐项决定：按投影构造列（M1，附语义验收）、Query 内逐列 memo（M2）、摘要计算移出全局锁、只为变化的 Job 生成快照；拆分请求处理与快照输出放最后。由 Lead 在现有阶段授权内逐项取舍，涉及产品默认值的由所有者决定；未采用的写明理由 | [#592](https://github.com/prisena/prisena/pull/592) 已合入（`927200dc`），原生验收通过；[实现与复测](plugin-followup-runtime-costs-20261004.md) |
| 4 | Authoring helpers | 以 CSV 与 Parquet 的真实重复为依据。若采纳 M1，列注册是第一个按类 helper；契约测试 helper 与更靠近插件的 conformance fixture。不先替换全部 trait，不建通用框架 | [#593](https://github.com/prisena/prisena/pull/593) 已合入（`46815562`），复核与原生验收通过；见下文“第 4 阶段” |
| 5 | 执行器、公平与资源策略 | Query executor 线程模型、跨 Window 公平和整体资源策略另立设计，依据 release 与真实进程测量；涉及默认值或上限时说明是拒绝新工作、取消 Job 还是终止共享 Worker | [#594](https://github.com/prisena/prisena/pull/594)，测量与设计交付完成，复核通过；[测量与设计](plugin-followup-runtime-policy-20261005.md)，两项设计未实现；见下文“第 5 阶段” |

## 不做的事

- 第三方插件、WASM、热替换、版本区间协商、独立查询进程；多源 JOIN 等产品需求确认后再设计。
- 流式 ExecutionPlan（M3）、Session 级整表缓存、未经语义证明的 filter/limit 下推。
- `pending` 显式上限或新的拒绝路径；除非第 2 阶段的证据支持，也不做 Window round-robin 或独立的 credential-wait 容量。
- 每操作类型化 request、schema 注册生成。
- 把 Generation 摘要移到 bulk lane：只有未来插件需要超过单条控制消息的摘要时才评估。

## 第 1 阶段：控制消息预算

- **契约**（`prisena-format-plugin-contract`）：
  - `RESULT_SNAPSHOT_RESERVE_BYTES` 为 4 KiB；`MAX_RESULT_ENVELOPE_BYTES` = 64 KiB − 4 KiB = 60 KiB。
    `MAX_GENERATION_RESULT_ENVELOPE_BYTES` 与 `MAX_QUERY_RUN_ENVELOPE_BYTES` 都由它派生（原为 256 KiB 与 128 KiB）。
  - `MAX_INLINE_PRIVATE_REQUEST_BYTES`（32 KiB）从 Host 移入契约，并新增 `QUERY_SUBMIT_RESERVE_BYTES`（8 KiB）。
    `MAX_QUERY_SETTINGS_SNAPSHOT_BYTES` = 64 − 32 − 8 = 24 KiB（原 64 KiB）。
  - 64 个输出、512 B 路径等单字段上限保留，由聚合额度先行约束。
  - `submit_fits_control_message` 与 `encoded_message_bytes` 按通道实际发送的 protobuf 形式测量。
  - 语义修订：`generation-worker-local-publication-claim` 升到 v2，新增 `result-envelope-within-one-control-message` v1。
    proto 与描述符未变，协议仍是 v3。
- **Worker runtime**：`execute_generation_job` 在输出校验与私有结果大小检查之后、claim 之前构造候选 envelope，
  先用真实 `serde_json` 序列化检查额度，再过契约校验器。超额为 `resultTooLarge`（`result-envelope`），
  其他不合法为 `invalidGenerationResultEnvelope`；两者都清理 staging，disposition 为 `NotPublished`，Worker 不关停。
  claim 与 rename 之后只返回已校验的 envelope；`finish_success_locked` 的校验保留为后备，行为不变。
- **Host 与 Core**：`prepare_job` 在 staging 之前，按通道实际发送的形式（含 call context 与最宽请求号）测量整条 Submit；
  装不下时返回新的 `WorkerConnectionError::RequestTooLarge`，Core 映射为 `payloadTooLarge`（`job-request`），连接保持 live。
  staged input 机制与设置语义不变：staged 的 Submit 先用与 staging 返回值等大的引用测量，通过后才 staging。
- **余量的实测证明**（debug 单元测试，arm64 macOS，Rust 1.98.1，本分支）：

  | 消息 | 编码大小 | 余量或上界 |
  | --- | --- | --- |
  | 生产 `JobRecord::snapshot` 构造的最宽结果快照，envelope 恰为 60 KiB（Query 与 Generation 相同） | 63,149 B，envelope 以外 1,709 B | 外层余量 4,096 B；消息 65,536 B |
  | 最宽 Query submit：32 KiB 内联请求 + 24 KiB 设置 + 其余字段最宽 | 59,065 B，其余 1,721 B | Query submit 余量 8,192 B |
  | 声明允许的最宽设置快照（64 个设置，键与选项都到上界） | 21,458 B | 24,576 B |
  | 含该设置快照、各字段都到上界的 Run envelope | 27,163 B | 61,440 B |
  | 最宽本地 Open、远程 Open、Generation submit（各带 32 KiB 内联请求） | 42,823 B、40,656 B、41,660 B | 65,536 B |
  | 最宽凭据（8 KiB 访问键、16 KiB 密钥、32 KiB 会话令牌） | 58,190 B | 65,536 B |

  最宽结果快照的测试对 `JobSnapshot`、`ResultReference`、`JobProgress`、`CredentialRequest` 和 `WorkerJobTiming`
  逐字段穷尽解构，逐一断言宽度。快照消息新增字段时测试无法编译，必须先把新字段的最宽值放进夹具；
  编译通过本身不算余量证明。
- **验收映射**：
  - G1：`the_widest_result_snapshot_fits_one_control_message`。
  - G2：`an_undeliverable_generation_fails_before_it_publishes`，用 64 个输出、路径与键都到上界的合法计划，
    在 claim 前失败；staging 与目标都不存在、`NotPublished`，Worker 未关停，随后的 Generation 正常发布。
  - G3：`a_generation_at_the_envelope_budget_delivers_what_it_stated`（envelope 恰为额度），
    契约侧 `the_result_budget_bounds_the_whole_envelope`（额度内有效、多 1 字节 `BoundsExceeded`）。
  - G4：Host 通道测试 `an_undeliverable_generation_fails_alone_and_the_channel_carries_on`，
    超额 Generation 只得到普通失败快照，同一连接随后的 Open 成功，连接保持 live。
  - G5：`result_envelopes_are_held_to_the_shared_budget`，Host 接受恰为额度的 envelope，拒绝多 1 字节的。
  - G6：现有 cancel fence、no-replace rename、staging 清理等 Generation 测试全部通过。
  - Submit：契约测试 `a_query_submit_at_its_bounds_fits_one_control_message`、`authorities_at_their_bounds_fit_one_control_message`，
    Host 测试 `a_submit_past_its_control_message_is_refused_before_staging`。
  - 判别性：临时去掉 claim 前的校验后，G2 与 G4 都会失败。
- **验证**：
  - `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
  - `cargo test --workspace --locked`：601 passed、0 failed、6 ignored。
  - `bun run build` 通过；`bun test tests`：1431 pass。
  - `wire:check`（schemas 未变）、`format-plugins:check`、`plugin-imports:check`、`frontend-selection:check`、
    `default-worker:check`、`format-host:check`、`marks:check` 与 `git diff --check` 通过。
  - 真实进程冒烟（`bun run worker:build` 后 `cargo test -p prisena-default-worker --lib spawned_worker -- --ignored`）：
    3 passed，覆盖 Job channel 上的 Open 与 Generate 发布。
- **原生验收**（[记录](plugin-followup-phase1-native-acceptance-20261004.md)）：2026-10-04，用 `030bf147` 构建隔离 debug app
  与开发版 Worker（build `6dc498b34453fff7`）。以下用例全部通过，Host 日志无错误：
  - 原生选择器 Open、浏览到 Page 明细、Preview 翻页；
  - COUNT 与元数据表 Query、失败语句保留旧 Run、hold 后取消（含 Run 后立即取消）；
  - Generate，DuckDB 独立回读，打开并查询产物；
  - 生成取消与生成中关窗：都未发布，staging 已清除。
- **未覆盖**：现有产品插件（TPC-H 至多 8 个短路径输出、Parquet 设置）碰不到这些上界，界面上没有可见变化。
  超额路径（Generation envelope 超过 60 KiB、Submit 超过 64 KiB、接近 24 KiB 的设置快照）只由单元测试与进程内通道测试驱动。
  Worker 丢失与 Retry、远程、多窗口、dark 与 release 包不在这次原生验收内。

## 第 2 阶段：测量

- **交付**：5 个默认 ignored 的进程内探针与探针脚本参数。生产代码、公共契约、wire/proto、依赖、权限与 fixture 都不变；
  计数、计时与锁采样只在测试代码里。
  - `prisena-parquet`：写合成 fixture，在默认 Open 预算下 capture，直接给三张元数据表的 batch 函数计时。
  - `prisena-default-worker`：经 Host API 服务真实 Parquet adapter。外包一层只转发的探针 adapter，记录每张元数据表的实际 scan 与构造；
    运行 12 条有界语料、规划与执行分段，以及构造期间的取消。
  - `prisena-format-plugin-host`（通道压力）、`prisena-format-worker-runtime`（state 锁）、`prisena`（JobEventHub 凭据串行与跨 Window）。
  - 测试辅助的改动：Host 查询测试可以包一层 adapter；通道测试可以按给定的 Worker 策略与 Open 最大响应启动；新增执行器分段计时函数。
  - `scripts/probe-plugin-runtime.py`：去掉写死的 opt-level 0，改为 `--profile unoptimized|optimized`，两档各用独立 target，
    `CARGO_BUILD_JOBS=2`。新增 `metadata`、`pressure`、`lock`、`hub` 阶段，默认仍是 2026-10-02 的五个；
    输出记录构建档、机器、负载、探针源码摘要与 fixture 摘要。
  - 文档：`docs/BUILD.md` 写明 `--profile` 与新阶段；`CHANGELOG.md` 记一条。
- **运行**：2026-10-04，Apple M2 Max（arm64，12 个逻辑 CPU），`318dc378` 加本分支探针（源码摘要 `2c887adc…`）。
  两档各完整运行一次，原始 JSON 留在 `target/`。命令、样本数与局限见[测量记录](plugin-followup-runtime-measurements-20261004.md)。
- **主要数字**（优化 / 未优化；未注明的是中位数）：
  - 默认 Open 预算保留了 500,000 个 Page（148.4 MB）。Column Chunk 先撞上单 subject 192 MiB：本文形状下 237,632 个可保留，
    247,344 与 262,144 个被拒。
  - 每次 scan 都构造整张表。Page 上限处 `pages` 每次构造 62 / 187 ms、61.8 MiB，而除 `SELECT *` 外计划只投影 0–3 列。
    自连接、重复 CTE、`UNION ALL` 各构造 2 次，`information_schema` 0 次。
  - 构造期间的取消：Ack 在 0.1 / 0.26 ms 内返回，但 Canceled 要等计划里的构造全部完成（Page 上限处自连接 132 / 460 ms）。
  - 结果收尾在全局 state 锁内计算 SHA-256（源码如此）。外部采样观察到的最长锁不可获得区间：8 MiB 约 23 / 234 ms，64 MiB 约 177 / 1,873 ms。
    它与运行时自报的收尾时长（含等锁）、同期 channel 视图的最慢调用以及同尺寸 SHA-256 一致；这是观察与推断，不是锁内的精确计时。
    无竞争时为 1,024 个 Job 调用 channel 视图只要 0.3–0.8 / 1.1–1.2 ms。
  - 通道：8 个线程取消 512 个 Job 时，cancel 的 p99 为 2.0 / 7.1 ms；250 ms 的进度节流成立。
    采样的在途峰值在 submit 与 cancel 时与并发调用者数相同（1 与 8），丢弃与释放时为 12 / 13，超过 8 个线程；handle drop 未专测，不能据此认定固定上界。
  - 默认结果池先被字节数卡住：同一 Worker 至多接纳 8 个 Query（声明 64 MiB）或 32 个其他 Job（声明 2 MiB）。
  - JobEventHub 逐个等待凭据，期间同一连接的事件推送都停下；两个等凭据的远程 Job 占满 2 个 Open slot。
    另一 Window 的短 Job 在两个 1.5 s 的长 Job 后面排队约 1.4 s。
    生产中经 `ApplicationRegistryState` 与 SQLCipher vault 的实际解析耗时未测。
  - 附带观察：Host 拒绝不合语法的凭据错误码时，Worker 上的 Job 占着 Open slot，直到 `credentialWaitSeconds`（15 s）到期。
    没有找到能走到这一路径的生产输入，记为可能的小修复点。
- **第 3 阶段候选排序**（数字只作依据，不作门槛；由 Lead 在现有阶段授权内逐项取舍，涉及产品默认值的才由所有者决定）：
  1. 把结果摘要（SHA-256 与 envelope 序列化）移出全局 state 锁。推荐首先做：锁外计算，锁内只核对与写入；行为、协议与快照内容不变。
  2. M1 按投影构造列。推荐，附复评 §7.2.4 的语义验收，含 0 列投影时 `COUNT(*)` 仍由统计回答。
  3. JobEventHub 的凭据应答不阻塞同连接的事件推送。不在原第 3 阶段清单内，由 Lead 在阶段授权内取舍；不涉及产品默认值。生产中的解析耗时未测。
  4. M2 Query 内逐列 memo：只惠及自连接、重复 CTE 与 `UNION`，随 M1 评估。
  - 不采纳：只为变化的 Job 生成快照（无竞争时 1,024 个 Job 的 channel 视图调用不超过 1.2 ms，不是瓶颈）；
    拆分请求处理与快照输出（C1）与 `pending` 显式上限（Ack 为毫秒级，采样的在途峰值没有随 Job 数增长；这不证明固定上界）。
  - 留给第 5 阶段：准入的字节耦合、跨 Window 排队与凭据等待占 slot，属于默认值与产品决策，由所有者决定。
  - **Lead 取舍**（复核 #591 后）：第 3 阶段初步采用摘要移出 state 锁、M1 按投影构造、Hub 凭据应答与事件读取解耦；
    M2 等 M1 之后的数字再评估；只为变化的 Job 生成快照、C1 与 `pending` 上限不采用。
- **验证**：
  - `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
  - `cargo test --workspace --locked`：601 passed、0 failed、10 ignored，多出的 4 个 ignored 是新探针。
  - `default-worker:check`（含元数据 Query 探针所在的 `plugin-parquet,query,generate`：28 passed、8 ignored）与 `format-host:check` 通过。
  - 探针脚本两档各完整运行一次，每个探针都输出了终态记录；`git diff --check` 与相对链接检查通过。
- **未覆盖**：spawned Worker、WKWebView、release 包与 x86_64；远程（S3）的凭据、HEAD 与读取；
  超过控制超时的 Host 停顿；大规模 handle drop 突发。
- **复核修正**（Lead 复核 #591 后，只改文档与 PR 正文；探针源码、原始样本与数字都不变）：
  - 凭据解析的生产路径改为当前的 `ApplicationRegistryState`、connection authority 与 SQLCipher vault（Keychain 已退役），并写明真实解析耗时未测。
  - 锁的数字改称外部采样观察到的不可获得区间与调用耗时，写明观察线程调度与相邻短锁的影响、生产代码没有插桩；
    “主要是 SHA-256”保留为推断，不是性能承诺。
  - 在途峰值只在 submit 与 cancel 条件下与调用者数相同，丢弃与释放时为 12 / 13；不再概括为等于调用者数或固定上界。
  - 授权表述改为由 Lead 在阶段授权内逐项取舍，涉及产品默认值的才由所有者决定。

## 第 3 阶段：运行时成本

- **取舍**（Lead 复核 #591 后，在阶段授权内决定；不涉及产品默认值）：
  - 采纳：摘要移出 state 锁、M1 按投影构造列、JobEventHub 凭据应答与事件读取解耦。
  - M2 待 M1 后的数字再评估，结果为暂缓（见下）。
  - 不采纳：只为变化的 Job 生成快照、C1、`pending` 上限。
  - Query 默认并发与时限、Open slot、跨 Window 公平与资源策略留给第 5 阶段；authoring helper 留给第 4 阶段。
- **实现**（提交 `acbe521d`，#592 复核修正 `13048891`；详见[实现与复测](plugin-followup-runtime-costs-20261004.md)）：
  - Worker runtime：成功结果在 Tokio 已有的 blocking pool 上准备（对原样保留的字节算 SHA-256，并序列化 Query 或 Generation envelope 的传输 JSON），之后才取 state 锁。
    锁内照旧核对 identity、policy、coverage、预算、源、取消、Session、publication 与终态。执行时限仍只覆盖 adapter。
    锁内的契约校验器仍把 envelope 序列化一次（不超过 60 KiB，Query 另有设置快照），作为原子收尾的后备校验保留，不为移走它新增公共契约 API 或改 build identity；实测收益来自 payload 的 SHA-256。
    准备保存 envelope 的序列化结果，失败时由锁内照旧处理；只有准备 panic 才按 fail-stop 停止 Worker。`finalization_micros` 包含准备。
  - M1：Parquet leaf 为三张表各写了一个私有的逐列 builder；SDK 新增 `RetainedTable::projected`，仍规划 `MemorySourceConfig`；整表 helper 保留。不是第 4 阶段的通用 helper。
  - JobEventHub：凭据应答是连接 watch 拥有的 `JoinSet` 任务，应答结果在 watch 循环里处理；每个 readiness 尝试只应答一次。
    Job 离开 watch 时它的应答被中止，未完成的解析被丢弃，不 supply。trait 文档改正：远程匿名 Job 也请求凭据。
    结束的任务按任务身份对回它的 Job：只有当前应答会被处理，被替换或已退役的应答不影响较新的尝试或其他 Job。
    当前应答 panic 时，该 Job 的 watch 以一次 Host failure 结束，并经已有取消路径在 Worker 上取消它，立即释放 slot。
  - 协议 v3、DTO/wire、静态插件、一个 Worker 二进制与每插件一进程、源 Revision 与只读语义、Generation claim 与 rename、结果额度、TTL、准入、凭据 vault 策略都不变。
    依赖、锁文件、fixture、mock、Tauri 权限、CSP 与 CI 也不变。
- **测试**：
  - 准备期间的 cancel、源 fence、owner 释放与已发布 Generation 的竞态。
  - 摘要与 envelope JSON 的对应。
  - “准备不占锁”的判别性测试：把准备放回锁内即失败。
  - leaf 与 SDK 的投影语义。
  - 整表与按投影构造的 SQL 语料对照：tracked fixture 与合成文件，单分区按原顺序逐行比较，多分区时无 `ORDER BY` 的语句按行的多重集比较。
  - 经 Host 的元数据 `COUNT(*)` 与 `sourceChanged`。
  - 用可控假凭据与闸门的 Hub 测试：取消、关窗、连接失效时放弃应答；逐个 `await` 时前两项失败。
  - #592 复核后补：应答身份（过期 panic、被替换的尝试、同一尝试两次、退役的应答）；应答 panic 时一次终态并释放 slot（去掉取消即失败）；
    隔离匿名 registry 中按注册表方式预留并解析的成功 lease 经并发 watch 供给后释放；解析期间撤销源 Revision 时晚到应答被丢弃、预留的 lease 释放。
    过期与 registry 层的晚到结果由 core 的 `declared_expiry_blocks_every_later_lease_request_at_the_boundary` 与 `pending_session_credential_resolution_retains_binding_and_rejects_late_result` 覆盖。
- **复测**（与第 2 阶段同一探针、构建档与 fixture；优化 / 未优化）：
  - 外部观察到的锁不可获得区间（每种尺寸 5 次的中位数）：8 MiB 由 23 / 234 ms 降到 0 / 0.045 ms（0 表示没有超过 20 µs 的区间），64 MiB 由 177 / 1,873 ms 降到 0 / 0.063 ms；
    单个样本最长 0.03 / 0.081 ms。没有观察到不等于锁内没有成本。
  - Page 上限处：`COUNT(*)` 的 Job 67 → 1.7 ms，单列构造 61.8 → 3.8 MiB，自连接 152 → 47 ms。构造期间的取消 132 → 27 ms。
  - 64 个 2 MiB 结果的突发 387 → 45 ms。
  - 同连接本地 Job 的完成不再等远程凭据解析（返回后 0.2 ms 推出）。
  - 构造次数、Run 的 `tables` 与计划算子与第 2 阶段逐条相同。
  - 通道 Ack 与第 2 阶段相当。
- **M2 暂缓**：M1 之后自连接、两次引用的 CTE 与 `UNION ALL` 仍各构造两次，但都是窄构造。
  主要残余成本是自连接的第二侧（Page 上限约 12 ms，占该 Job 的四分之一）；CTE 的两次合计 4.7 ms，`UNION ALL` 两侧都是 0 列。不足以引入 Query 内列缓存的生命周期与内存成本。
- **证据边界**：
  - 复测是进程内测量。
  - 远程（S3）凭据、HEAD 与读取仍未测：凭据改动只由假凭据与进程内 Worker 证明，真实解析耗时未测。
  - 锁与在途峰值是外部采样，生产代码没有插桩。
- **验证**（最终实现 `18bc9b2a`，工作区只差文档）：
  - `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
  - `cargo test --workspace --locked`：623 passed、0 failed、10 ignored（本阶段新增 22 个测试，ignored 仍是那 10 个探针）。
  - `bun run build` 通过；`bun test tests`：1431 pass。
  - `wire:check`、`format-plugins:check`、`plugin-imports:check`、`frontend-selection:check`、`default-worker:check`、`format-host:check`、`marks:check` 与 `git diff --check` 通过。
  - 真实进程冒烟（`bun run worker:build` 后 `cargo test -p prisena-default-worker --lib spawned_worker -- --ignored`）：3 passed。
- **复核修正**（#592）：
  - Hub：应答任务 panic 不再被吞掉（见上）。
  - 文档改正：锁内仍有有界的 envelope 校验序列化；准备保存序列化失败、由收尾照旧处理；锁观测分开写中位数与单个样本的最长值；M2 的残余成本以自连接第二侧为主。
  - 测试改正：在最终实现上第一次跑 `default-worker:check` 时，SDK 的投影对照测试失败：默认并行度下 filter 的输出经过重分区，批次顺序不固定（此前几次运行碰巧通过）。
    改为单分区；Parquet 的语料对照加一组单分区、全部按原顺序比较，多分区时无 `ORDER BY` 的语句按行的多重集比较。之后 SDK 测试连续 25 次、语料测试 8 次通过。
  - 探针源码因测试改动而变了摘要。上面第 3 阶段的数字绑定 `acbe521d`（探针摘要 `3bbc721d…`）；修正提交上只重测了 Hub 阶段，另存为新的 JSON（见记录）。其余阶段被测的代码只多了注释，没有重测。
- **原生验收**（[2026-10-05 记录](plugin-followup-phase3-native-acceptance-20261005.md)）：已补做。
  - 用现成配对隔离 app（构建提交 `5ec62084`，生产代码同 `18bc9b2a`；验收 checkout `628f1172`），10:30–10:39 完整流程，10:42–10:45 重复记录 staging 存在与清理。
  - 原生选择器 Open、Schema/Row Group/Chunk/Page 明细、三页 Preview；data COUNT；元数据 COUNT（实际 Raw 物理计划为常量 12 上的 `PlaceholderRowExec`）、窄列与全列 Query；Plans/Arrow 与 row_groups 列补全；失败保留旧 Run；持有的 Query 取消后再查询，均通过。
  - SF 0.01 的 8 个输出经 DuckDB 独立回读，打开 nation 后 COUNT=25、MIN=ALGERIA；SF 1 取消与生成中关窗均完成 drain、清理 staging，未发布部分批次，关窗退出 Host/Worker。
  - native 日志与转发的 WebView performance 记录无意外错误；专用 Web Inspector 控制台未打开。远程凭据、多窗口/主题、release 等未覆盖；本次不扩展性能或远程验收。
  - Vite/app/Worker 与临时 caffeinate 已清理，正式 `app.prisena.desktop` 目录 metadata 与正常 `target/debug` 二进制摘要未变。
- **此前阻碍保留为历史**：2026-10-04 22:20–2026-10-05 01:22 屏幕锁定，任何界面用例都未运行；最终配对 app 当时已构建但未启动。
  2026-10-05 09:39–09:44 的再尝试仍实际锁屏，只核验产物/启动描述，没有运行界面用例。最早 `acbe521d` app 也不作为证据；这些尝试均不计入上面的通过。

## 第 4 阶段：Authoring helpers

- **PR**：[#593](https://github.com/prisena/prisena/pull/593) 已合入，squash 提交 `46815562`；复核与原生验收通过。
- **变基核对**：文档冲突保留了两阶段的完整验收记录；变基结束的 `5a01ee1a` 与变基前 `49afab39` 的 Git tree 完全相同。后续只更新本台账与 PR 正文，沿用已记录的代码门禁和原生证据。
- **评估**（只读，基于 `5ec62084`）：
  - 元数据表的 schema 与按下标的 builder 分开维护：只有 Parquet 有固定列的保留表。CSV 在 `data` 之外不登记表，它的列在 Open 时推断。
    同类型、同可空性的两列在字段表里换了位置而 builder 没跟着改，Arrow 不会报错；按投影对照整表的测试两边出自同一组 builder，也看不出来。
  - fixture、catalog 与请求构造：lifecycle catalog 已经只在 contract 定义一次。进程内 Worker 接线有 5 处、分属 4 个 crate，各自的 adapter、policy、catalog 与 epoch 是刻意不同的；
    要共享它，就得让一个 crate 的普通依赖同时到达 Worker runtime 与 Host 的 `WorkerConnection`：Host 的 crate 由 `format-host:check` 禁止，Worker crate 由 `default-worker:check` 禁止；否则只能新建测试 crate。
    脚本化 adapter、Host 与 Worker 两层的请求、source authority 的构造，也各自在测不同的 authority 或上限。
  - 文档 recipe：“一处共享编辑”写于 #517，早于 #559 的 conformance 门禁；没有列出 SDK 的 test-support、保留表的写法和各类改动该跑的检查。
- **取舍**（Lead 决定）：
  - 采纳：Parquet 三张元数据表的私有列定义，加按列名对照 parquet-rs 独立读数的测试；owning docs 的 recipe 修正；conformance 里 Parquet 的 Query 拆成自己的 case。
  - 不采纳：SDK 的列注册 API、新的 test-support 或 Worker runtime 普通依赖边、新的测试 crate、万能 adapter。
    row_groups 中恒等的 `uncompressed_bytes` 与 `total_byte_size`、配置里冗余的 `operation_contract` 字段，以及第 5 阶段的默认值，都不在本阶段处理。
- **实现**（`ea19981d`、`3b271014`）：
  - `prisena_parquet::metadata_tables`：每张表一份私有列表，每列一条 `Column`，写明 SQL 名称、Arrow 类型、可空性和从保留行构造该列的函数；schema 由列表派生，投影按列表位置构造。
    删掉了按下标的 match、不可达的 `no_such_column` 和各表各自的收集闭包，换成按 Arrow 类型的五个收集函数。
    `METADATA_TABLES`、`ParquetMetadataTable`、各 `*_schema`、`*_batch`、`*_projected` 与 SDK 的 `RetainedTable::projected` 不变。
    行仍在第一列被构造时才收集；重复的列只构造一次；空投影保留真实行数且不收集；越界的投影在构造之前失败。
  - 行数（实测）：生产部分由 410 行变为 468 行。42 列各成一条三行的定义，加上五个收集函数，比原来的字段表加下标分支多 58 行；收益在于名称与读数不再分处，而不是行数。
  - conformance：共享的 `query_count` 只数 `data` 与 Open 声明的每张表；Parquet 的 Query case 指向 `parquet_query_count`，先跑共享部分，再断言 Row Group 行数之和与 Page 和 Column Chunk 的连接。CSV 的 case 不变，没有新 trait 或注册权威。
  - 协议、DTO、schema 的列名、类型、可空性与顺序、值与行序、投影与统计、预算、authority 和呈现都不变；依赖、feature、锁文件、生成器、CI、fixture 与 mock 也不变。
- **测试**（`prisena-parquet` 的 `metadata_tables`）：
  - `the_structure_tables_state_the_footer_by_column_name`：row_groups 的 10 列、column_chunks 的 17 列，按列名对照 parquet-rs 在 Open 之外独立读出的 footer。
    `logical_type` 只要求非空：它是 Inspection 自己的标签规则，没有独立读数。
    对照两份文件：tracked demo 文件（12 个 Row Group 都是 500 行、15 列），以及测试时写出的 varied 文件。
    varied 文件的 3 个 Row Group 分别有 2、5、9 行，带排序声明；`name` 依次有 1、2、3 个 null 和 bloom filter；`score` 不写统计，所以它的计数与上下界是 NULL，而不是空串；
    另有重复列 `tags`；Page header 为版本 2，每个数据 Page 至多两行。
  - `the_pages_table_states_the_footer_and_offset_index_by_column_name`：
    - 每个 Column Chunk 的 Page 头与正文之和，等于它的压缩与未压缩大小；数据 Page 的值数之和，等于 Chunk 的值数。
    - 数据 Page 的位置、首行，以及头加压缩正文，与 offset index 相同；字典 Page 位于 footer 记录的字典偏移处，不算数据 Page。
    - 只有版本 2 的 header 声明行数：行数之和等于 Row Group 的行数，null 数之和等于 Chunk 统计中的 null 数。
    - 逐页的 header 字段（`header_bytes`、逐页的 `num_values` 与 `uncompressed_bytes`、版本 1 的 null 数、`previewable` 的依据）是 inventory 的事实。
      它们由 `inspection.rs` 的 Page header 测试（`page_header_preserves_raw_crc_and_statistics_exactness`、`local_page_header_reads_one_prefix_but_reports_only_consumed_header_bytes` 等）
      与 `lib.rs` 的 `exposes_dictionary_and_data_pages_as_the_deepest_parquet_level`、`random_access_page_detail_matches_the_local_live_read_projection` 覆盖。
  - `a_column_is_built_once_and_only_when_projected` 改用测试表：未投影的列一旦被构造就 panic；空投影不收集行；重复的列只构造一次；越界的投影先失败。
  - 原有的投影对照、空表与按结构计数的测试，native 的 SQL 语料（25 条 × 3 种配置），以及经 Host 的元数据 Query 测试，都没有改动。
- **判别性 mutation**（本地，未提交）：每次只在一张表的列表里交换两条同类型列的名称，制造名称与读数错配，跑 `metadata_tables` 的测试，然后恢复原文件。11 次交换中，10 次让新测试失败：
  - row_groups：`num_columns`↔`file_offset`、`compressed_bytes`↔`total_byte_size`；
  - column_chunks：`physical_type`↔`codec`、`compressed_bytes`↔`uncompressed_bytes`、`min_value`↔`max_value`、`num_values`↔`compressed_bytes`；
  - pages：`header_bytes`↔`compressed_bytes`、`num_values`↔`num_rows`、`file_offset`↔`uncompressed_bytes`、`null_count`↔`first_row_index`。
  - 其中只有 3 次也让原有测试（`every_retained_structure_is_one_row_of_its_table`）失败，pages 的 4 次全靠新测试发现。
  - 唯一没有被发现的是 row_groups 的 `uncompressed_bytes`↔`total_byte_size`：两列取自 footer 的同一个字段，值恒等，交换不改变任何值。
  - 每次之后都恢复原文件，工作区没有差异。
  - conformance 的拆分另做一次核对：在 `parquet_query_count` 末尾临时加 panic，Parquet 的 Query case 在它之前的结构断言全部通过之后失败。证明该 case 确实执行，随后恢复。
- **一次性 schema 与 Open 证据核对**：在 worktree 里按文档的两条命令重录 Browser Mock（`plugin-parquet,query` 与 `plugin-csv,query`）。
  - Parquet 的 75 个录制文件中，74 个逐字节相同，其中包括携带三张表列名与类型的 `open.json`。只有 `query-run.bin` 不同：
    Arrow 行和计划证据以外的 header 字段逐字节相同；计划证据遮掉时间戳、时长、指标值和字节数之后也相同。
  - CSV 不链接 `prisena-parquet`，它的 `query-run.bin` 同样只差计划证据：运行时噪声、一个 `elapsed_compute` 记为 `NOT RECORDED`，以及扫描对象名由中性路径变成 `source`。
    后者来自 #579 的 `SCAN_LOCATION`，晚于这份录制所在的 #577，与本阶段无关。
  - 录制已恢复，没有提交任何录制或 fixture 差异。
- **复测**（优化档，只跑 metadata 阶段）：
  - 条件：
    - 与第 2、3 阶段同一脚本、同一构建档、2 个 Cargo job，worktree 用自己的 target；合成 fixture 的 SHA-256 与第 3 阶段逐个相同。
    - 提交 `3b271014`，工作区干净。探针摘要 `f28a8c61…`，与第 3 阶段复核 Hub 时相同，探针源码自 `5ec62084` 未变。
    - 原始样本 `target/runtime-probes-followup4-optimized.json`，未入库。
  - 与第 3 阶段（`acbe521d`）逐条对照：每个 fixture、每条语句的构造次数、实际构造的列、构造字节数和 Run 的计划算子都相同；`COUNT(*)` 仍然构造 0 列、0 字节。
  - Page 上限处的耗时中位数没有变差：
    - 直接构造：整表 66.9 → 53.4 ms，单列 4.7 → 3.5 ms，三列 11.8 → 8.4 ms；
    - 经 Host 的 Job：`COUNT(*)` 1.7 → 1.3 ms，窄列 6.8 → 6.2 ms，`SELECT *` 67.0 → 56.7 ms；
    - 构造期间的取消：26–27 → 20–21 ms。
  - 两次运行开始时的负载不同（2.9 对 1.3），这些下降不作为本阶段的性能结论。
- **验证**：
  - 条件：实现提交 `3b271014`，工作区只差文档。用 worktree 自己的 target，`CARGO_BUILD_JOBS=2`；为节省磁盘设了 `CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_TEST_DEBUG=0` 与 `CARGO_INCREMENTAL=0`。
  - `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。
  - `cargo test --workspace --locked`：625 passed、0 failed、10 ignored。比第 3 阶段多 2 个测试，即两项按列名的对照；改写的 `a_column_is_built_once_and_only_when_projected` 不算新增。
  - leaf 与 native：`cargo test -p prisena-parquet --lib` 83 passed、1 ignored；`cargo test -p prisena-plugin-parquet --all-features --lib` 19 passed，含 SQL 语料。
  - `default-worker:check` 通过：各插件选择的 check、test 与 clippy，测试合计 491 passed、0 failed、61 ignored。
  - `format-host:check`、`format-plugins:check`、`wire:check` 通过；`git diff --check` 与相对链接检查通过。
  - 前端没有改动，不重跑 `bun test` 与前端构建，沿用第 3 阶段的前端门禁。
- **原生验收**（[2026-10-05 记录](plugin-followup-phase4-native-acceptance-20261005.md)）：10:40–10:41，用本阶段现成配对 app（build `cf087f5d`，代码同 `3b271014`；验收 checkout `ce2ec372`），真实 WKWebView/native picker。
  - 元数据 `COUNT(*)` 返回 12，实际 Raw 物理计划为常量 12 上的 `PlaceholderRowExec`；窄列与 `SELECT *` 返回 12 个 Row Group，列名、可见类型、500 行/15 列与 phase 3 一致，三条 Query 均保留了实际计划。
  - native 日志与转发 WebView performance 记录无意外错误。专用 Web Inspector 控制台、远程、其他 UI 流程与 release 未运行；不把 phase 3 的 app 或 Browser Mock 当作本阶段通过。
  - app/Worker 与 Vite 已停，正式应用 metadata 与常规 debug 二进制摘要未变。
  - 保留阻碍历史：2026-10-04 22:20–2026-10-05 01:22 的锁屏期没有界面用例；2026-10-05 09:39–09:44 再确认仍锁屏时本阶段只核验产物、未启动，不计为通过。
- **复核修正**（Lead 复核 #593 后，只改文档）：
  `PLUGINS.md` 原称 Arrow 只因类型不符或非空字段出现 null 而拒绝批次，范围太宽。
  改为：Arrow 按 schema 校验批次结构（列数、长度与行数、类型）与非空字段的 null，但无法判断类型与可空性都相同的列是否放在正确的名字下。

## 第 5 阶段：执行器、公平与资源策略

- **PR**：[#594](https://github.com/prisena/prisena/pull/594)，base `main`（第 4 阶段 squash 提交 `46815562`）。测量与设计交付完成，Lead 复核通过；设计 A/B 未实现，产品默认值没有改变。
- **集成核对**：第 3、4 阶段分别在 `927200dc`、`46815562` 合入，独立原生验收已通过。第 5 阶段变基后的 `0aa3304f` 与原复核 head `52100b88` 的差异只在验收文档、索引和台账；全部代码与脚本相同，探针摘要仍为 `ebed2e68…`。历史数字继续绑定 `895be4af`，没有覆盖原始样本；最终只补台账与 PR 状态，不重复测量。
- **范围**（Lead 决定）：一个 test/docs PR，最初 stacked 在第 4 阶段分支，随后变基到 main。
  - 用有界的真实 SQL 对照 spawned release Worker 与进程内的优化档；`queryConcurrency=2` 与 `targetPartitions=1` 只作测试设置对照。
  - 现有执行器探针在优化档重跑一次，作为 cfg(test) 的候选实验，不是生产执行器。
  - 写出执行器、公平与资源两项设计，不实现；不改默认值。
  - 生产逻辑、契约与 wire、依赖与锁文件、feature、权限与 CSP、vault、fixture 与 CI 都不变。
- **实现**（`895be4af`）：
  - 新的 ignored 探针 `host_query_tests::policy_probes`（[源码](../../crates/prisena-default-worker/src/host_policy_probes.rs)），用同一组工作负载跑两遍：
    `HostedPlugin::start`（进程内）与 `HostedPlugin::spawn`（`PRISENA_SMOKE_WORKER` 指向的二进制，经 Host 的 supervisor、Seatbelt 与 Hello）。
    工作负载有四类：Page 上限处的元数据 `COUNT(*)`、窄列与 `SELECT *`；`representative` 的分桶自连接聚合；运行中的取消；两个 Window。
  - 取消与第二个 Window 的提交，只有在确认前一个 Job 仍是 Running 时才计数；结果都按 DuckDB 从文件算出的值校验；每个 Query 带 60 s 执行时限作兜底（生产默认没有时限）。
  - 进程读数：`proc_pid_rusage` 与 `proc_pidinfo`。CPU 时间的单位先对照 `getrusage` 实测（Mach 时间单位，每单位 41.67 ns）；footprint 与线程每 10 ms 采样；lifetime max 只在检查点记录。
    采样线程与第二个 Window 在插件之前 drop；测试最后断言没有残留的 Worker 子进程。
  - 探针脚本新增需要显式点名的 `spawned` 阶段：在独立 target 里按默认配置构建 release Worker（不含 test controls），并记录两边实际的 rustc codegen 选项、二进制的 SHA-256、buildId 与 fixture 摘要。
    脚本开头“从不构建产品二进制”“test profile 所以没有 LTO”的表述按实际情况改正。
  - `HostedPlugin` 的 Open 与等待循环提取为接受 Workbench 的 `open_in`、`wait_for_in`，供第二个 Window 共用，原有调用的行为不变。
    spawned 与 fixture 辅助函数只放宽了可见性。
- **测量**（提交 `895be4af`，工作区干净，探针摘要 `ebed2e68…`；release Worker 的 SHA-256 `3df08339…`、buildId `6dc498b34453fff7`；Apple M2 Max；详见[记录](plugin-followup-runtime-policy-20261005.md)）：
  - 两边的 codegen 选项相同（`-C opt-level=3 -C embed-bitcode=no -C strip=debuginfo`，都没有跨 crate LTO）。同一 Query 在两种模式下的执行时间相当：CPU 聚合 212 / 209 ms，长连接 580 / 576 ms。
  - 运行中的取消：Ack 0.14 ms，但 Canceled 在取消后 384 ms 才出现。被取消的执行（590 ms）不比完整执行短：取消在执行结束时才生效。之后 Worker 不再占 CPU，但这不证明子任务都已排空。
  - 两个 Window：默认并发 1 时，B 的 1.7 ms Query 等 A 剩余的约 518 ms；并发设为 2 后，2.8 ms 完成，A 没有变慢。
  - `targetPartitions=1`：执行快约 5%，结果帧 471 → 116 KB。
  - 执行器探针（优化档）：MD5 聚合在 current-thread、2 线程、4 线程下为 36.3 / 18.7 / 10.6 ms。
  - spawned Worker 的 footprint：启动 15 MB，开三个文件后 150 MB，峰值 241 MB；线程 6–7 个。
- **设计**（未实现，见记录 §4–§6）：
  - A：Query 执行器。建议先评估每个 Query 一个多线程 runtime，有界的是 async worker 数 k；调用 `block_on` 的 Job 线程、blocking（默认 512）与收尾另算。
    `executorThreads=1` 保持 current-thread builder。drop runtime 仍等任务结束，所以许可仍在任务结束之后归还；它能否让长连接那样的计划更快变为 Canceled 未验证。
    进程共享 runtime 不作为第一步：`JoinSetTracer` 与计划包装只是可行性候选。
  - B：跨 Window 公平与进程资源预算。按 Window 轮转只改变排队次序；进程级的 Query 内存池与 CPU 预算需要新的 Worker 设置与 SDK 接口。
    共享池的预留在 Query 归还许可前归零，是要实现并验证的不变量，不能靠 drop runtime 保证。每种上限写明是拒绝新工作、取消 Job 还是终止共享 Worker。
  - 默认值只列出给所有者的取舍，不提出数值。
- **更正**（写在新记录 §1.1、§2.5，历史记录不改）：
  - 第 2 阶段所说“优化档不是带 LTO 的 release profile”：release 同样没有跨 crate LTO，两边的 codegen 选项相同。
  - 第 5 阶段只读预评估（未入库）中的几处说法也已改正：“一个 Query 只用一个线程”“blocking pool 无界”“10/76 是线程上界”。
- **验证**：
  - `cargo fmt --all -- --check` 通过。
  - `default-worker:check` 通过：用 worktree 自己的 target，`CARGO_BUILD_JOBS=2`、离线，`CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_TEST_DEBUG=0`、`CARGO_INCREMENTAL=0`。
    各插件选择的 check、test 与 `-D warnings` 的 Clippy（`--all-targets`，会编译 ignored 探针）都通过；测试合计 491 passed、0 failed、65 ignored。
    比第 4 阶段多出的 4 个 ignored，是新探针出现在编译了 parquet 与 Query 的 4 种选择里。
  - 探针脚本通过 `py_compile` 与 `--help`。spawned 阶段先在未提交的工作区跑了两次 quick，再在 `895be4af` 上做一次预热加 5 轮的完整运行，同时跑了 `query` 阶段。
  - `git diff --check` 与改动文档的相对链接检查通过。
  - 没有生产、桥接或前端改动，所以没有重跑 workspace 全量测试、前端门禁与 `format-host:check`，也不做第 5 阶段的原生验收。
- **复核修正**（Lead 复核 #594 后，只改文档与 PR 正文；探针、脚本、数字以及 `895be4af`、`ebed2e68…` 的绑定都不变）：
  - A1 的“有界”只指 async worker 数 k。总 CPU 预算要核算调用线程、blocking 上限与收尾；线程与许可边界用配置和测试计数证明，采样只作旁证。
  - B2 的预留归零改为要实现并验证的归还不变量，写明共享池与预留由谁拥有、持有，结果与证据不能把预留带过终态。
  - A2 的 `JoinSetTracer` 与计划包装改称可行性候选，写明各自覆盖不到的任务。
  - 推断限定在观察到的范围：
    - 12 个分区的开销只针对这次自连接聚合；
    - 取消直到执行结束才生效是观察，长 poll 与协作调度只是原因候选；
    - `queryExecutionSeconds` 不给其他 Window 的总等待固定上界。
  - PR 正文改正：`open_in` 与 `wait_for_in` 是提取出来的测试辅助，行为不变；只有 spawned 与 fixture 辅助是改了可见性。
- **原生验收**：本阶段只有测试与文档，没有行为变化，不需要原生验收。
  第 3、4 阶段于 2026-10-05 解锁后分别通过[完整流程](plugin-followup-phase3-native-acceptance-20261005.md)与[元数据 Query](plugin-followup-phase4-native-acceptance-20261005.md)原生验收。此前锁屏尝试保留为未运行，不计入通过。

## 本轮交付结果

五个阶段的实现、测量、复核与所需验收均已完成，按 #590–#594 各一个 PR 交付。
第 1–4 阶段已顺序合入，第 5 阶段通过本台账所在的 #594 收尾。
原生验收绑定记录中的配对产物与源提交；变基只合并文档，不扩大远程、release 或性能证据范围。
第 5 阶段提出的执行器、公平调度与进程资源策略仍为后续设计，具体产品默认值保留给所有者决定。


## 第 5 阶段实施：线程与窗口调度（2026-10-05）

本节接续已合入 #594 的测量与设计，以上历史原文和样本绑定保持不变。
所有者已要求先落地 A1 与 B1，使用独立分支 `claude/followup-5-executor-scheduling`，
基于 main `7eddb6975a7d07adefa546a8b4c2c4f9f63183ca`，另交付一个实施 PR。

- **交付**：已完成，[#595](https://github.com/prisena/prisena/pull/595)，base `main`，
  标题 `feat: configure Query executor threads and rotate queued Windows`。
  Orca Worker 完成实现、测量、原生验收和有界 callback 诊断；Lead 已复核源码/JSON/SHA，
  接受自动门禁、真实 Worker 测量和本阶段原生验收。未归因警告及重复页检查缺口见原生记录，
  不把本阶段结论扩展为所有 callback 无害或取消延迟已解决。
  不把锁屏期间未运行的流程标为通过。
  复核后 13:11:40 CST 文档完成时的一次只读检查仍 locked，未启动 app/Vite 或 watcher；
  当时 native 用例继续 blocked/未运行；该次与 12:13 证据保留。
  用户解锁后 13:22 一次只读检查已 unlocked，13:23–13:52 实际运行，见下方原生记录。

- **实现**：每 Query 的 `executorThreads=1` 保持 current-thread，2–16 为有界 async
  worker pool；设置、声明、冻结快照和 Run 的 Summary 显示实际执行值。
  每 class 按真正拥有 Workspace 的 Window 轮转，同 Window FIFO，保留非抢占和现有容量。
- **边界**：同步 runtime drop 排空任务与线程后才返回；nested blocking 上限显式保留 512，
  调用线程与收尾另算。唯一 slot 内长 Query 仍让其他窗口等待。A2/B2 与新默认值未做。
- **契约**：公共引擎设置由四项增至五项，settings profile 为 v2；已有 scheduling semantic
  revision 为 v2，protobuf v3 不变。设置/Run/Submit 的预算常量不变。
- **判别性测试**：真实 1/2/4 runtime、旧设置迁移与冻结；真实 Host 的失败/取消/owner close
  排空；合法多 Session 的轮转、FIFO、增加 slot、减少 slot 非抢占、owner 清理。
  临时 `shutdown_background` 变异被终态测试拦住，恢复后通过。
- **检查**：workspace 634 passed、0 failed，fmt/Clippy；全部 Worker 选择 513 passed、
  65 ignored、0 failed，conformance/图/all-targets Clippy；Bun build 和 1433 tests，wire、
  format-plugins、imports、selection、engine-free Host、marks 均通过。新测量参数另经
  all-capability Clippy 与 Python 检查。最终 release/新配对开发 Worker spawned 烟测各 3/3。
- **测量**：最终干净代码提交 `fb7fd51962906086ae55dc7a1facc7c7a96e7546`，
  harness `98660a1c…`，release Worker `7b59fdba…`、buildId `b1a7b7de12888ca2`。
  1/2/4 线程 CPU 聚合 211/125/81 ms，长连接 570/333/190 ms，CPU 总量增加。
  50 ms 取消点形成后终态延迟 523/127/146 ms，取消未普遍解决；200 ms 首轮样本另存，
  4 线程已提前正常完成的轮次不算取消。全部合法三 Window/五 Session 队列为
  A1→B1→C1→A2→A3；唯一 slot 非抢占，B 仍等 A1。默认值未改。
- **记录**：[实现与验证](plugin-followup-executor-scheduling-20261005.md)、
  [测量](plugin-followup-executor-scheduling-measurements-20261005.md)、
  [原生状态](plugin-followup-executor-scheduling-native-acceptance-20261005.md)。
  12:13/13:11 locked 历史用例未运行，不沿用第3/4阶段通过。本次 checkout `95f49b46`
  与配对源 `fb7fd519` 仅文档差异，SHA/codesign/describe 复核后真实运行：线程1/2/4/Restore1
  与旧 Run 不变、Plans/Arrow、inspection/失败取消恢复、两个真正 owning Windows 的四个合法
  Sessions 轮转/FIFO、SF0.01独立回读/nation、SF1 live staging取消及关窗均通过；minimum
  1080×700/light/dark/焦点滚动已查。专用 Inspector Errors 为空，missing callback 警告根因/
  回归未定，原样保留。Restore1 原 Run 详细 Plans/Arrow 未重开、native 三 Window/重复性能、
  远程/CSV/release/完整布局矩阵不计通过。Restore1 详细页追加检查在 14:03 一次只读检查
  发现重新锁屏，未运行界面用例并停止追加 app/Vite/caffeinate；无 watcher。13:54 与 14:04
  清理确认无 app/Worker/Vite1439/caffeinate，
  正式 app metadata、根 default debug/fixture SHA 未变，main 干净。仅文档收尾，无源码修改
  或重跑已有门禁/测量，ignored evidence 不提交。


## 第5阶段实施：Worker Query资源策略（2026-10-05）

本节接续已合入#595的A1/B1，实施#594 §5.2中本轮授权的B2子范围，以上历史原文与样本不改。基线main `ff2e7d311cc10c5e6c42968161dea8a4e548ecd2`，独立worktree/branch `claude/followup-5-resource-policy`，交付由 [#596](https://github.com/prisena/prisena/pull/596) 承载。实施与限定原生验收（包括item8）完成，Lead最终复核通过；实际合入状态以PR为准。下文保留逐次交付时的状态、产物绑定、警告与缺口。Worker负责本地提交，Lead负责线上操作。

- **决定/实现**：ADR-0169；每插件Worker共享Query fallible内存预留额度与冻结executorThreads加权执行额度，null默认不新增约束。try_grow local/shared同时约束且回滚；grow真实overcommit。两值所有实际变更及时ACK target、旧cohort含queued/credentials/canceling完成后原子激活latest target，新Query暂拒，其它class/result claim继续。fixed bounded bypass保留WindowFIFO/B1。独立account验零在prepare/终态/许可归还之前，实际HashJoin plan reservation泄漏使epoch失败。
- **生成/范围**：22设置、Run envelope v2、typed ACK读取与旧文档缺省null；Rust→schema/wire/真实Parquet与CSV录制。descriptor/semantic/build identity同步，protocol v3仍精确匹配。原defaults/依赖/locks/features/权限/CSP/vault/canonical不改；A2、RSSwatchdog、扫描磁盘预算、新默认值未做。
- **判别性测试**：真实local/shared拒绝回滚、consumer ID/split、grow/shrink唤醒、零注册/预留、实际HashJoin retained plan，双层guard变异判红；queued/active/credential与资源变动、latest/撤回/null、40次完成race、固定bypass/不同class/close/cancel、producer/epoch/revision/ACK序列。去掉local回滚也判红，恢复后通过。
- **自动门禁**：workspace654 passed/0 failed，完整fmt/all-targets Clippy；全10选择574 passed/69 ignored/0 failed（重复选择），Parquet/CSV conformance；Bun1438 tests/build与最终文案55tests/build；wire/format/import/selection/default-worker/Host双target/marks通过。最后复核仅影响模块追加runtime92+既有confinement2/core112与Clippy通过；test-only harness另fmt/Clippy。实际composition维持24KiB/60KiB/64KiB常量，widest settings21458、Run27470、Submit59065、full snapshot63149、ResourceReport/Reply13335/13373B。
- **测量绑定**：最终干净代码 `03d983c0ce0f72c44c775f5890553b5171045bad`，harness `65df5b33…`，releaseWorker `949f7305…`、buildId `9ad0b5b005401080`。真实两个CPU Query k1/2/4同时Running；local/shared分别耗尽；Sort actualspill3次/294181416B，HashJoin开spill仍耗尽；真实weighted三Window先小Query后heavy、旧queued k4 grandfather到新target1均成功，组终态预留/units为0。单次/缓存负载限制保留，grow overcommit真实未形成。release/本阶段paired devWorker spawned各3/3通过，均无WebView/native picker。
- **取消局限**：实际cancel三组形成，same Session后续COUNT均sourceChanged，reopen后均32768；不改读失败退休fence行为，不凭源码未变排除回归。首轮受该Session污染的后两cancel/weighted/cohort样本不算通过；JSON和解释保留，最终harness隔离合法Sessions并要求CPU组成功。
- **原生**：新app源705fc626/独立identifier/1440，SHA/codesign/describe已核验。17:36:19 CST一次只读console检查locked，所有native资源/Query/inspection/Generate/light-dark/min/focus/Inspector均未运行，app/Vite1440/caffeinate未启动，不开watcher，#595 pass不延伸。浏览器1441仅新行/显式synthetic Run卡片布局，任务页/Vite已清。
- **记录**：[实现](plugin-followup-resource-policy-20261005.md)、[测量](plugin-followup-resource-policy-measurements-20261005.md)、[原生状态](plugin-followup-resource-policy-native-acceptance-20261005.md)。历史#594/#595及callback证据未重写。代码与docs分开提交，二进制/JSON/日志/截图只留ignored target；当次native与Lead合入仍待完成；后续实际运行见末条。
- **清理**：18:32:59 CST核对正式app metadata/root normaldebug/canonical SHA未变、根main ff2e7d3 clean、任务进程/1440/1441为空、paired SHA/签名/describe不变；可用25.435GiB。只清理Lead授权的旧execution-build与本任务resources-build可重建缓存，其它历史产物/样本/日志/fixture均保留。完整隔离证据留ignored。

- **#596复核修正**：4ed3854f/3ec7f733将两项资源控件改为QueryJobs-only，Query关闭的inspection/Generate-only目录与bundle均明确排除，22项持久化不变；SettingsWindow全部五来源经统一采纳，document revision及exact producer/entry/epoch sequence不倒退，unknown/停启/双producer保守处理。真实入口乱序与明确ID测试先红后绿；完整crossstack门禁及新paired Worker三条spawned烟测通过，详见实现末节。
- **兼容取消基线**：[新独立报告](plugin-followup-resource-policy-cancel-baseline-20261005.md)对main ff2e7d31兼容旧Worker及B2关闭/开启共享，k1/2/4真实Running后200ms取消；三组各3/3同Session sourceChanged，控制/newOpen均正常。此症状在B2前已存在，具体reader触发尚未直接追踪；建议独立小followup，不在#596放松源fence。旧03d测量绑定和限制保持。
- **20:46历史原生尝试/隔离**：新pair编译源 `3ec7f7333b3a85e09664402009dc2e8dbdef8496`，独立review identifier/1442，SHA/签名/describe完成；`2026-10-05T20:46:26.023755+08:00`一次检查仍locked，所有native NOT RUN，app/Vite/caffeinate未启动，无watcher。17:36旧尝试保留，#595不延伸。`2026-10-05T20:46:53.776645+08:00`正式app metadata/root debug/canonical/fixture不变，root main clean，任务进程与1440–1443 listener清空。PR仍draft，Lead后续处理push/线上正文/验收与合入。

- **解锁后实际原生**：[独立记录](plugin-followup-resource-policy-native-acceptance-20261005.md#actual-native-acceptance)，21:06–21:45 CST，checkout735c8de5/new pair source3ec7f733、review identifier/1442。真实Open/Schema/Preview/RG/Chunk/Page、data/metadata Query、初始Plans/Arrow、Run k1/2/4和旧frozen值、null↔limits/范围/explicit Refresh/unknown、fresh两个old accepted Query grandfather/target/effective/drain/新Query拒绝/latest激活、真正owning Window weighted2→4、shared耗尽后同SessionCOUNT恢复、失败/hold取消恢复；SF0.01/DuckDB8文件/nation、SF1cancel/Windowclose live staging清理无部分发布、light/dark/1080×700/focus/Tab/System恢复。原生CPU取消未形成、专用Inspector未打开、部分重复Plans/Arrow及三Window/fairness竞态未运行，不延伸Host/旧验收。COUNT实际3capture warnings保留；CPU cancel/sourceChanged pre-B2限制与callback未归因不变。21:46:01正式app metadata/debug/canonical/fixtureSHA不变、root main clean、本任务app/Worker/1442/caffeinate清空。只有docs回填，不重跑gates/probes，#596仍draft由Lead处理remote/最终合入。

- **WebView console窄门禁准备**：Lead已接受/push9c4e57a1的上述scoped通过，LOCAL_ACCEPTANCE item8仍需专用Console。clean9c4e57a1新console identifier/1444 Host正常dev debug assertions=true，29922222…；原样Worker f950a241…/build b0d2367226dbfedd，profiles差异和artifact完整绑定见[记录](plugin-followup-resource-policy-native-acceptance-20261005.md#inspector-console-gate)。新Host库真实admission/shutdown通过；21:54:37CST唯一console检查locked，Inspector/全部focused新增native NOT RUN，无app/Vite/caffeinate/watcher。22:00:19隔离无变/无残留，15.093GiB；旧native/JSON/两B2app均保留，不重跑全gates/probes，不豁免Console门禁、不宣称合入。后续只补Console与k2/k4详细页，已接受整套inspection/Generate/Window流程不重复。

- **专用Console补验完成**：[真实记录](plugin-followup-resource-policy-native-acceptance-20261005.md#focused-console-acceptance)，22:05–22:19CST，clean9c4e57a1新console identifier/1444，Host29922222…正常dev assertions=true、原样Worker f950a241…/buildb0d2367226dbfedd。真实Inspector Console/空search/All-Errors-Warnings与正确CG截图；Errors为空，32次四id missing-callback警告原样保留、未归因。COUNT/失败保留旧Run/hold取消同SessionSELECT2、null↔256/4/Refresh、k2/k4逐一Plans与Arrow、共享耗尽同SessionCOUNT2097152、结算预留/units0、Restore1/null新Run与旧k4冻结保持通过；既有CPU取消及其它未覆盖不扩展。22:19:09隔离metadata/debug/fixtures/新旧apps不变、root main clean、任务Host/Worker/Inspector/Vite1444/caffeinate清空，14.883GiB、无cache删除。只docs收尾，不重跑gates/probes、不改历史原生绑定。B2实施与限定原生验收包括LOCAL_ACCEPTANCE item8完成；#596交Lead最终复核/合入，尚不宣称已合入。
