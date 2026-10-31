# 远程湖仓 marker 与 Catalog（WP14 / D11）：设计调研

日期：2026-10-31。

**状态：** 设计调研与推荐，已由协调者以“owner 授权委托（2026-10-31）”的名义采纳为 [ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md)。本文不是已实现能力、native 验收或依赖采用。入库时只修正链接，并在几处加“入库说明”（ADR-0242、ADR-0243 的结论，以及 vsftpd 不可浏览的事实）；其余正文保留调研时的基线与行号。

**基线：**
- main `6b3373ea`，读自只读参考 worktree `sb-main-ro`。下文的 `文件:行` 都指这个提交。
- FTPS 连接（WP11b）尚未合并，读自本地分支 `sb/wp11b-ftps-connections`（`b5248cf0`，修复轮中，内容会变）。WP11b 已于 2026-10-31 以 #937 合入 main（`893bc680`）。

**决策门：** [执行计划](storage-browser-execution-plan-20261029.md)第 2 节的 D11。ADR 编号 0244。

## 0. 结论摘要

**(a) 远程 marker：** 推荐只做**被动布局提示**（Layout Hint，下称 R0）。
- 适用于 S3、SFTP、FTPS 的 Storage Browser 浏览。
- 只根据**该目录自身已被观察到的**列举行，按已准入声明的目录 marker 规则判断“该目录具有某表格式的布局”。
- 不发任何额外请求或 probe，不获取凭证，不新开 Slice。
- 只报阳性；多个格式同时命中时保留歧义；部分列举不得出“不是表”的结论。
- 提示走一个独立的 wire 字段。它不是识别候选，也不进入 Open 选择。
- HDFS、Local 与 legacy 路径不变。

**远程表 Open：**
- 不提供。提示携带由 native 计算的 callability，现阶段四个表格式在 S3/SFTP/FTPS 上一律为 `Unsupported`。Explorer 如实标注“远程表读取不可用”。
- 不提供“下载为本地副本再 Open”。理由见第 5.3 节：闭包选择、撕裂、名字映射、范围与证据边界。它与 WP12 显式捕获副本模式的关系见第 5.4 节。

**主动远程 marker 探测：** 延后。触发条件是某个表插件对该来源获得远程 Open 权限，这属于表格式计划的范围变化。届时它的 marker 按现有资格规则自动进入识别。第 5.2 节给出届时的预算草案。

**(b) Catalog：** 不做。ADR 记录这一范围决定、任何未来 Catalog 都必须满足的不变量 C1–C6，以及重新评估的触发条件。

**不变的部分：**
- 无新依赖，无 Tauri capability 或 CSP 变化，无新凭证来源，无新的网络可达范围。
- 不改 Delta/Iceberg/Paimon/Hudi 计划已定的 source/profile 边界。
- 需要 owner 本人决定的事项：无。

## 1. 问题

1. **远程 marker。** 在 S3、SFTP、FTPS 的浏览中，要不要识别湖仓表根？HDFS 按现有决定不做。如果识别：
   - 怎么识别；
   - 探测预算多少；
   - 歧义和未知结果怎么处理；
   - Explorer 里怎么呈现。
2. **识别之后。** 能否 Open？表插件只支持本地目录时，是如实标注“远程表读取不可用”，还是提供显式的“下载为本地副本再 Open”？如果是后者，它的证据边界是什么，与 WP12 的显式捕获副本模式是什么关系？
3. **Catalog。** 要不要接入 Hive Metastore、Glue、Iceberg REST、Unity 等 Catalog？这是产品范围变化。需要给出做、不做或最小切片的推荐，并说明凭证、网络能力与 Source Admission 的关系。

## 2. 约束

### 2.1 产品范围

- `AGENTS.md:264`：Parquet 是唯一的默认产品，“remote/catalog/Generate promotion remains outside scope”。
- 表格式计划把远程存储与 Catalog 列为 owner 明确选择的范围外：
  - `docs/TABLE_FORMAT_PLUGIN_PLAN.md:113–114`、`:211–215`（“deferred by the owner's explicit scope choice”）；
  - ADR-0188 第 25–26 行，ADR-0213 第 25–26 行，ADR-0214 第 13 行；
  - `docs/PAIMON_PLUGIN_PLAN.md:24–25`；
  - `docs/HUDI_PLUGIN_PLAN.md:22`、`:524`（“Remote mounts… Out of this local scope”）。
- S3 文档：
  - 范围不含“full-data-object staging fallback, persistent data cache, saved Session, catalog”（`docs/S3_REMOTE_READING.md:35–39`）；
  - “Parquet is the only format with a remote reader today; ADR-0155 removed … remote adapters and their multi-object closure logic”（`:437–440`）。
- 执行计划 `docs/research/storage-browser-execution-plan-20261029.md:31–36` 把以下几项列为不在范围内：远程写入、复制或双向同步；Catalog 接入与远程表 Open（D11、WP14）。
- 完整设计：
  - 第 1 节第 20 行：本次“同步”不包括文件复制、上传、双向同步或远程写入；
  - 第 15 节第 396 行：更大的无序目录与 Catalog“不以本次设计直接批准新依赖/凭证/持久化政策”。
- 本 lane 的协调约束：除非明确写成“需要协调者批准的范围变化”，否则不提出修改表格式计划已定的 source/profile 边界。**本推荐不提出这类修改。**

### 2.2 识别契约

- **完整设计第 12 节（第 347–353 行）：**
  - 候选规则来自已准入的 format declaration，Browser 不另建格式清单；
  - 已列出的名称/类型优先，展开或选中目标的必要 marker probe 次之；
  - 权限失败、超时、预算耗尽、未知错误都不写成“不支持”；多个命中保留歧义；
  - 候选与当前可用操作分别呈现；
  - HDFS v1 不做 marker probe；
  - 真正 Open 时才验证格式；
  - Catalog reference 要进入 Source Admission 重新检查。
- **B19（第 439 行）：** 探测按兴趣与预算执行，不 N+1 放大；歧义与未知保留；不自动开放表读取。
- **ADR-0190 第 31–35 行：** 规则只有在其实现已准入本地 Open 权限时才参与本地识别；“A remote-only peer cannot cause local marker probes.”
- **`docs/PLUGINS.md`：**
  - `:3628–3638`：目录 marker 是 1–4 个字面相对路径，全部必须匹配；没有枚举或载荷读取；只有 ENOENT 才算缺失；“Local eligibility derives from actual Open source authority”。
  - `:3680–3684`：对象存储发现只按扩展名识别，不读字节。
- **ADR-0239 第 2 条：** 识别从不枚举其他目录、从不获取凭证；HDFS 后台识别仍关闭。

### 2.3 各来源的探测成本与预算（现行）

| 来源 | 现行 Driver 能力 | 一次独立探测的代价 | 依据 |
| --- | --- | --- | --- |
| S3 | 不支持 probe | 一次 HTTPS LIST。后台操作按 WP9 的 FreshPerOperation 每个有限操作取一次 lease；后台最多用每个 Binding 每分钟 4 次中的 3 次；挂载手势不消耗 | `driver/s3/mod.rs:672–673`；`docs/S3_REMOTE_READING.md:279–304`；`policy.rs:509` |
| SFTP | `PathResolvable`（LSTAT） | 每个操作新开一条 SSH 连接并登录；每个 Connection 每分钟最多 4 次连接尝试（owner 已接受），在 DNS/TCP 之前扣除；后台须留 1 次 | `docs/ARCHITECTURE.md:2486`；ADR-0240 第 10 条；`policy.rs:320` |
| FTPS | 不支持 probe；`begin` 只接受从头开始的整目录列举 | 每个操作新开一条 TLS 控制连接并登录，从不复用；MLST 550 含混 | `docs/ARCHITECTURE.md:2530–2531`；`driver/ftp/mod.rs:417`；执行计划第 8.1 节 |
| HDFS | `RangeRelisting` NotQualified | 不适用（不做） | ADR-0227 第 5 条；完整设计第 12 节第 351 行 |

另外：
- 契约中的 `NameBindingProbe` 只用于“同一目录内已驻留名字”的复核（`contract.rs:1289–1300`），表达不了“在尚未观察的子目录里找 marker”。主动探测需要契约变更请求。
- 后台识别的公平额度是 1 个 permit、每秒 16 次、最长等待 30 s（`policy.rs:497`，D8 提议值）。

### 2.4 凭证、网络与 WebView

- 凭证来源只有 vault-static 与 anonymous（ADR-0152；`docs/CREDENTIAL_VAULT.md:272–276`）。秘密只经 native sheet 进入，不进 WebView。
- WebView 不做网络访问：
  - capability 只有 `core:default`，主窗口另有窗口拖动（`src-tauri/capabilities/default.json`、`editor-window.json`）；
  - 全部网络 I/O 在 Host 或 Worker；
  - CSP 目前为 `null`（`SECURITY.md:840`），是发布前的安全门之一（`SECURITY.md:968`）。
- 远程模式 Worker 的 Seatbelt profile 允许向任意地址外连（`SECURITY.md:820`），因此“由 Worker 去连接 Catalog 返回的地址”在 OS 层面没有拦截。端点权限只能靠 native 逻辑保证。
- 没有依赖决策，不新增依赖（`AGENTS.md`；执行计划第 6.2 节）。

## 3. 现状（代码事实）

### 3.1 已准入声明中的目录规则

| 插件 | targetShape | sources | 目录 marker | Open picker | 依据 |
| --- | --- | --- | --- | --- | --- |
| delta | directory | localDirectory | `_delta_log`（directory） | directory | `plugins/formats/delta/plugin.json:31–38、49` |
| iceberg | directory | localDirectory | `metadata`（directory） | tableWithMetadata | `plugins/formats/iceberg/plugin.json:20–29` |
| paimon | directory | localDirectory | `schema`（directory） | directory | `plugins/formats/paimon/plugin.json:21–39` |
| hudi | directory | localDirectory | `.hoodie`（directory） | directory | `plugins/formats/hudi/plugin.json:20–38` |
| parquet | file | localFile、localDirectory、remote | `.parquet`/`.pq` + PAR1 | file | `plugins/formats/parquet/plugin.json:28–49` |

**纠正一处事实：** 本 lane 的指令把 Paimon 的特征写作 `snapshot/`。已准入声明实际使用的是 `schema`（`paimon/plugin.json:28`）。按“Browser 不另建格式清单”的约束，浏览器只能使用声明里的 marker，不能自行补 `snapshot/`。

**误报风险：** `metadata` 与 `schema` 是常见的目录名，会带来误报。本地也有同样的风险，但本地可以随后 Open 验证；远程不能 Open，用户无法自行消除歧义（见第 6 节）。

### 3.2 识别资格跟随 Open 权限

- `SourceMode` 由插件 Open 操作声明的权限推导：
  - 本地文件或目录读取得到 `LocalFd`；
  - `RemoteRead` 得到 `RemoteProxy`（`crates/prisena-format-plugin-host/src/description.rs:424–443`）。
- 本地识别只让含 `LocalFd` 的规则探测（`recognition.rs:309–314`）。
- 对象存储的扩展名集合排除目录 marker 规则，并要求模式匹配（`recognition.rs:147–160`）。它由 `src-tauri/src/format_plugin_runtime.rs:212–225` 以 `RemoteProxy` 构造。
- **结论：按现行规则，远程来源上合格的目录 marker 规则集合为空。** 远程识别“表根”本身就是对资格规则的修改，不是填空。

### 3.3 远程识别路径

- `RemoteRecognition::recognize` 对任何非文件一律返回 `NotTarget`；多格式命中返回 `Unavailable`（`crates/prisena-core/src/workspace_root.rs:1377–1400`）。
- Storage Browser 应用层：
  - `Recognizer::S3`、`Recognizer::Sftp` 都使用 `RemoteRecognition`（`workspace_browser/application/recognition.rs:13–27、122–130`）；WP11b 分支加入了同样做法的 `Recognizer::Ftps`；
  - 候选的 `callability` 恒为 `Unknown`（`:137`）。
- SFTP 行的 Open 由 native 拒绝。前端按 transport 隐藏 Open（`src/components/explorer/storageBrowserRows.ts:86–94`），而不是读 `callability`。
- 前端判断“可打开”时只看 `recognition.kind === "candidates"`，忽略 `callability`（`src/components/explorer/StorageBrowserTree.tsx:476`）。**因此，把表 marker 做成行级候选会让 UI 误以为可以打开。**
- wire 已有的相关结构：
  - `BrowserRecognition`（`wire.rs:168–179`）；
  - 带 `callability` 的 `BrowserFormatCandidate`（`:183–188`）；
  - `BrowserQualificationState::{Supported, Unknown, Unsupported, NotQualified, Disallowed}`（`:221–227`）；
  - `MAX_BROWSER_CANDIDATES = 64`（`:27`）；
  - `BrowserViewStatus` 只有 root/coverage/freshness/navigation（`:857–862`）；
  - `BrowserRemovalReason` 区分 `WindowEvicted`/`Filtered` 与 `ServerReportedWithdrawal`/`NotObservedInQualifiedRange`/`AbsentInAuthorizedView`/`DirectoryRebound`（`:839–846`）。
- 核心的 `next_recognition` 对 HDFS 直接返回 None（`workspace_browser/browser/recognition.rs:149`）。视图状态在 `browser.rs:1175` 一处构造。

### 3.4 远程读取与 Catalog

- 远程读取：只有 Parquet 有远程 reader（S3），S3 文档第 437–440 行。四个表插件只声明 `localDirectory`。本地 Open 依赖 descriptor 权限与本地成员发现（ADR-0189、ADR-0190）。
- **Host 侧的远程表选择通道已经存在：**
  - S3 的来源权限有 `RemoteSourceSelection::Table { relative_root }`（`crates/prisena-core/src/source_authority.rs:41–44、202–210`）；
  - Browser Open 对 S3 的目录或 Prefix 行会构造它（`workspace_browser/application/open.rs:69–79`）；
  - 但它须与所选 Open 操作声明的来源权限匹配，而目前没有任何插件对目录目标声明远程权限，所以这条路径不可调用。
- 因此 O3（远程表读取）在 Host 侧只需沿用现有的范围检查；主体工作在 Worker 侧，即格式专属的远程闭包与见证（**推断**）。
- Catalog：仓库里没有 Catalog 的 Connection 变体、settings 版本、vault envelope、命令或依赖。
  - 名为 catalog 的现有代码属于 DuckDB 内部目录与 Query 绑定（ADR-0219），与本题无关；
  - 早期设计只预留了 “Catalog Adapter seam”（`docs/research/storage-browser-design-20261029.md:202`；`storage-browser-layered-architecture-20261029.md:62–66`）。

## 4. 方案比较

### 4.1 (a) 远程目录的表布局识别

| 方案 | 做法 | 额外请求 | 契约影响 | 价值 | 主要风险 |
| --- | --- | --- | --- | --- | --- |
| A0 不做 | 维持现状：远程目录一律 NotTarget | 0 | 无 | 无 | 用户只能自己从列举里看出 `_delta_log/` |
| **A1 被动布局提示（推荐）** | 目录被展开（其 lease 存活）时，用它自己的已观察行匹配声明 marker | **0** | 一次契约变更请求：`BrowserViewStatus` 加一个可选字段；新增“布局提示”概念，与识别资格分开 | 浏览湖仓时能看出表根；如实说明不可打开 | 只在已展开的目录上出现；通用 marker 名会误报 |
| A2 主动探测 | S3 用带前缀的 LIST（max-keys=1），SFTP 用 LSTAT，FTPS 用 MLST，按可见或选中目录探测 | 每目录最多 marker 数次；SFTP/FTPS 每次独立操作还要一条连接加一次登录 | 新的 probe 形态（跨子目录的 marker 批次）需要契约变更请求，外加三个 Driver 的实现 | 父列举就能标出表根 | 见下文：成本高，而且结果无法用于 Open |
| A3 行级候选 | 把 marker 命中写进行的 `BrowserRecognition` | 取决于用 A1 还是 A2 | 违反 ADR-0190 与 PLUGINS 的资格规则 | 与 A1/A2 相同 | 前端把 candidates 当作可打开（`StorageBrowserTree.tsx:476`） |

**A2 的成本量化（推断，基于现行 D8 提议值与 owner 已接受的额度）：**
- **SFTP：** 每个独立探测操作要占用每分钟 4 次连接尝试中的 1 次，后台还要留 1 次，所以每分钟最多 3 个探测操作。一个窗口有 50 个子目录时，至少需要 17 分钟；期间可见目录 60 s 的校准下限会被挤占（`policy.rs:301–320`）。
- **FTPS：** 代价同上，而且 MLST 550 含混，Driver 本身也没有 probe 能力。
- **S3：** 单个请求便宜。但后台操作每次都要取新 lease（每个 Binding 每分钟后台最多 3 次）。要批量探测多个兄弟目录，又必须先发起契约变更请求。
- **共同的问题：** 在没有远程表 Open 的前提下，探测结果只是信息。用户展开该目录同样能看到 marker 名，探测的边际价值很低。

### 4.2 识别之后的 Open 呈现

| 方案 | 结论 | 理由 |
| --- | --- | --- |
| **O1 如实标注“远程表读取不可用”（推荐）** | 采纳 | 不扩大任何权限；callability 由 native 根据真实 Open 权限计算；与第 12 节“候选与可用操作分别呈现”一致 |
| O2 显式“下载为本地副本再 Open” | 本轮不做 | 见第 5.3 节：范围变化；闭包无法由声明给出；撕裂；名字映射；磁盘与隐私；证据只覆盖副本 |
| O3 远程表读取 | 不在本 lane 提出 | 这是表格式计划的范围变化，需要协调者批准。它需要格式专属的多对象闭包与逐成员见证，即重建 ADR-0155 删除的远程适配器，属于各表计划自己的工作 |

### 4.3 (b) Catalog

| 方案 | 协议与凭证 | 新依赖与网络可达范围 | 在没有远程表 Open 时的价值 | 结论 |
| --- | --- | --- | --- | --- |
| **K0 不做（推荐）** | — | — | — | 采纳 |
| K1 Glue 只读列举 | HTTPS JSON + SigV4。可以复用 S3 的签名与 vault-static AWS 密钥。Lake Formation 的 `GetTemporaryGlueTableCredentials` 会下发临时凭证 | Glue 区域端点是新的端点权限 | 只能列出库表名与 `s3://` 位置；位置落在已有 Mount 内时最多跳转浏览 | 不做 |
| K2 Iceberg REST 只读 | HTTPS + OAuth2 或 Bearer。`/v1/oauth/tokens` 已标为弃用；`/v1/config` 的 `overrides` 在客户端配置之后生效，可以改 warehouse；loadTable 可能返回 `config`、按前缀给出的 `storage-credentials` 与 `s3.remote-signing-enabled` | 需要 OAuth 与新 Connection 变体；服务端配置可能改写端点 | 只能看到名字与 `metadata-location` | 不做 |
| K3 Hive Metastore | Thrift 二进制 RPC（常见端口 9083），常配 SASL/GSSAPI Kerberos | 需要 Thrift 依赖；Kerberos 会扩大 KDC 的使用者，超出 HDFS 的 Reader 角色隔离（ADR-0224、ADR-0228） | 名字与位置 | 不做 |
| K4 Unity Catalog | HTTPS，`/api/2.1/unity-catalog`；PAT 或 OAuth；`POST /temporary-table-credentials` 下发 AWS、Azure 或 GCP 临时凭证 | 需要新 Connection 变体，并引入新的凭证来源 | 名字与位置 | 不做 |

外部依据：
- Iceberg REST OpenAPI（`open-api/rest-catalog-open-api.yaml`）：`/v1/config` 的 `defaults`/`overrides`；`X-Iceberg-Access-Delegation` 取值 `vended-credentials`/`remote-signing`/`none`；LoadTableResult 的 `metadata-location`、`config`、`storage-credentials`（含 `prefix`）；`/v1/oauth/tokens` 的 “DEPRECATED for REMOVAL”。
- Unity Catalog OSS `api/all.yaml`：`generateTemporaryTableCredentials`。
- AWS Lake Formation API Reference：`GetTemporaryGlueTableCredentials` 返回 `AccessKeyId`/`SecretAccessKey`/`SessionToken`/`Expiration`。
- Hive Metastore 的端口与 SASL 是通行部署事实，本次未逐项核对官方文档（**推断**）。

## 5. 推荐设计

### 5.1 R0：被动布局提示

**定义。** 布局提示是 native 给出的一条观察陈述：“这个目录当前观察到的列举中，含有已准入插件 P 的全部目录 marker。”它不是识别候选，不是表 Revision，不授予任何读取权限，也不作为 Open 的输入。

**适用范围。**
- Root 类型：S3（通用桶与兼容端点；目录桶的浏览本身是 NotQualified）、SFTP、FTPS，限 opt-in 的 Storage Browser 路径。WP-F 切换默认之后随新路径生效。
- 不适用：
  - **Local**：已有带 Open 权限的主动 marker 识别（行级候选）；
  - **HDFS**：ADR-0227 第 5 条规定第一 cohort 不引入 directory-as-table，并且 `next_recognition` 对 HDFS 关闭。日后由 HDFS 轨道自行决定是否接入；R0 不发 RPC，与 D3 不冲突；
  - **legacy 路径**：不变。

**规则来源。**
- 由 native `RecognitionCatalog` 新增的访问器导出“已准入插件的目录 marker 规则”，与识别共用同一份编译结果与 `rule_version`。
- 规则对某种来源只能二选一：若对该来源**已具备识别资格**（插件对该来源有 Open 权限，按 ADR-0190 与 PLUGINS 的现行规则），就走行级识别；否则只能作为布局提示。同一格式不会在同一来源上既是候选又是提示。
- 现阶段四个表格式在 S3/SFTP/FTPS 上全部属于“仅提示”。
- 只有**全部 marker 都是单一路径组件**的规则可以被动评估。若有多组件 marker（例如 `metadata/version-hint.text`），需要列举更深一层目录，该规则不参与提示。当前四个声明都是单组件。

**匹配。**
- 名字：以原始字节严格相等匹配 marker。不做大小写折叠，不做 Unicode 规范化；非 UTF-8 名字不可能等于 ASCII marker。
- 种类：
  - marker 为 `directory` 时，匹配 Directory（SFTP/FTPS 的 Name facet）或 Prefix（S3 的 Prefix facet）；
  - marker 为 `file` 时，匹配 File（Name 或 Object facet）；
  - Symlink、Unknown、Unsupported 一律不匹配，与本地“symlink 拒绝识别”的效果一致。S3 中没有末尾斜杠的对象 `D/_delta_log` 是 File，不能匹配目录 marker。
- 行必须属于当前 capability epoch，且 `visible && !uncertain`，与 `entry_witness` 的过滤条件相同（`browser/recognition.rs:70–72`）。

**证据与生命周期。**
- 每个 lease 保留一组有界的 marker 证据记录，内容为 `(rule, marker, observation generation, capability epoch)`。
- **加入：** 行在投影中新增或更新、并满足匹配条件时加入或更新记录。维护代价与变化行数成正比。
- **保留：** 行因窗口回收（`WindowEvicted`）或过滤（`Filtered`）离开窗口时，**保留**记录。这样大目录滚动时不会闪烁。
- **删除：** 以下情况删除记录：
  - 行因观察离开视图：`ServerReportedWithdrawal`、`NotObservedInQualifiedRange`、`AbsentInAuthorizedView`、`DirectoryRebound`；
  - 同名行再次观察时种类不再匹配；
  - capability epoch 变化，按 CR-1 的规则退役旧 epoch 证据。
- **移除时机：** 删除必须在核心判定移除原因的当下进行。`projection.removal()` 对已清除的行一律返回 `WindowEvicted`（`projection.rs:701–715`），事后无法区分。
- **整体作废：** Rebinding（D4）、Revoked 或 TrustChanged 暂停、规则版本变化（按仍驻留的行重算）、lease 释放（例如折叠目录）时，提示作废或重算。
- **结论：** 提示只与支撑它的观察同生命周期，不跨 lease，也不跨进程持久化。

**歧义与未知。**
- 只发布阳性：存在一条或多条“全部 marker 有记录”的规则时，发布按 formatId 去重排序的格式列表（不超过 64；现阶段不超过 4）。
- 多个格式同时命中时全部列出，不选“最可能”的一个。
- 以下情况都不发布提示，也不发布“不是表”：
  - 列举仍是部分的；
  - marker 尚未进入窗口（SFTP/FTPS 无序，S3 的 `schema/` 可能排在很多分区目录之后）；
  - 覆盖受限；
  - 权限、超时或预算暂停。
- 远程目录行的行级识别保持现状 `NotTarget`，即“不是可识别的文件目标”，与布局无关。

**wire（契约变更请求）。**
- `BrowserViewStatus` 增加可选字段，建议命名 `layoutHint`，类型为 `BrowserLayoutHint { formats: Vec<BrowserFormatCandidate> }`，长度 1..=`MAX_BROWSER_CANDIDATES`，formatId 唯一且排序。缺省即没有提示。
- 它随现有的 Snapshot、Status 规则投递，ADR-0235 第 8 条不变。
- 由契约 owner 按执行计划第 5.2 节先提交一个只改契约的小 PR，并运行 `bun run wire:write`。

**callability。**
- 由 native 按“插件已准入的 Open 来源模式 × 端点种类 × targetShape”计算：
  - S3 目录：只有插件对目录目标具有 `RemoteProxy` 权限时才不是 `Unsupported`，而现在没有这样的插件；
  - SFTP/FTPS：没有对应的 `SourceMode`，WP12 落地前恒为 `Unsupported`。（入库说明：[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) 的 `capturedCopy` 只接受文件目标，WP12 落地之后，表格式在目录上仍为 `Unsupported`。）
- 前端不推断 callability。

**呈现（UI 选择，属于 CHANGELOG 与 ARCHITECTURE，不写入 ADR；owner 可否决）。**
- 位置：已展开的远程目录节点，以及 Mount 根本身就是表根时的 Root 标题。
- 形式：在识别标记位放一个次要标记，使用该格式 manifest 的 `open.icon`（`formatIcon`，`src/components/primitives/targetKindIcon.ts:28`）。歧义时使用中性标记，并在说明中列出全部格式。不新增 Semantic Mark；确需新增时按 `docs/SEMANTIC_MARK_SYSTEM.md` 的流程。
- 说明文字（`storageBrowser.layout.*`，示例）：“此文件夹的列举显示 Delta 表的布局。本构建中远程表读取不可用；Prisena 只从本地文件夹打开 Delta 表。”
- 交互：
  - 不提供 Open。双击和 Enter 照常展开或折叠，上下文菜单不出现 Open；
  - 通过 aria 描述供键盘与读屏获取；
  - 折叠后提示消失；
  - 不显示 spinner，不出现“非表”状态。
- 可选：S3 上的提示可以补一句“其中的 Parquet 文件仍可单独打开，但单独打开不会应用表日志”。这只是文案，不改行为。

**明确不做：** 不读任何文件字节，不发 HEAD、LIST、LSTAT、MLST，不排入 BackgroundRecognition，不取凭证，不新增 Slice 或调度类别，不缓存跨 lease 的阳性结果，也不改变 Open 选择与 `next_recognition`。

### 5.2 R1：主动远程 marker 探测（延后，草案）

**触发：** 某个表插件经它自己的计划与 ADR，对某种来源获得远程目录 Open 权限，即声明 `remote` 来源并有合格的多对象闭包。这时它的 marker 按 ADR-0190 与 PLUGINS 的**现行**资格规则进入该来源的识别，不再需要例外规则；该格式在该来源上的布局提示随之停止。

草案（届时由那份计划资格化，本次不批准）：
- **S3：**
  - 请求：每个“候选目录 × marker”最多发一次 `ListObjectsV2(prefix=<dir><marker>/, delimiter=/, max-keys=1, encoding-type=url)`；file marker 改用 `prefix=<dir><marker>` 加精确键比较。
  - 存在判定：返回任一键或 CommonPrefix。
  - 不存在：AWS 通用桶上是带时间区间的 `AbsentInAuthorizedViewAt`；兼容端点上为 Indeterminate。
  - 403 判为 Unavailable，不判为 NotTarget。
  - 候选目录：先取 ForegroundDirect 选中或展开的目录，用挂载代次，不取 lease；其次取可见窗口中的目录，每个父目录合成一个有限操作，最多 `probes.per_operation` 个请求（提议值 50），每个操作取一次 lease，计入每个 Binding 每分钟的共享额度。跨子目录的 marker 批次需要契约变更请求。
  - 负缓存：沿用 `probes.negative_cache`（500 条 / 2 MiB）与 TTL 60 s，父行观察代次或 capability epoch 变化时作废。
- **SFTP：** 只能搭载在父目录的列举操作上，同一会话、同一次登录：READDIR 完成后，对不超过 N 个可见子目录发 `LSTAT <child>/<marker>`。阳性需为 PathResolvable 且是目录；NO_SUCH_FILE 判为 Indeterminate，既不给提示也不给否定。不单独发起登录。
- **FTPS：** 不做。MLST 550 含混，每个操作都要 TLS 登录。
- **HDFS：** 由 HDFS 轨道决定。
- **验收：** 届时按 B19 测量请求放大（每个已列目录的探测数）与命中率。

### 5.3 远程表 Open 与“下载为本地副本再 Open”

**推荐 O1：** 不提供远程表 Open。提示的 callability 为 `Unsupported`，Explorer 如实标注“远程表读取不可用”。

**本轮不提供 O2（下载副本再 Open）。** 理由：

1. **范围。** 这是把文件复制到本地磁盘的新写能力。完整设计第 1 节与执行计划第 31–36 行都把复制排除在外；S3 文档排除整对象暂存与持久数据缓存。它需要独立的产品与安全 ADR，涵盖 native 目标选择、不覆盖、配额、清理、quarantine 属性与隐私。
2. **闭包无法由声明给出。** 只复制 marker 目录，表打不开（缺数据与 manifest）。复制整个目录则大小无界：历史版本、孤儿文件、已过期快照都在里面，真实表常有 GB 到 TB 级。若要正确地最小化复制，就必须解析 Delta 日志、Iceberg manifest、Paimon snapshot、Hudi timeline。这是格式语义：要么在 engine-free 的 Host 里写第二套解码器，违反“每个表 leaf 拥有自己的格式语义，不得有隐藏的重复解码器”（`docs/TABLE_FORMAT_PLUGIN_PLAN.md:435–440、475`）；要么让插件远程读取元数据，那就是 O3。
3. **撕裂。** 复制过程中可能有写入方提交。日志结构的表要求“先复制元数据，再复制数据”，才能在没有 vacuum 时得到某个版本的一致副本。但声明里的 marker 并不等于“元数据目录”：Paimon 的 marker 是 `schema`，而快照在 `snapshot/`、manifest 在 `manifest/`。格式无关的复制器无法保证顺序；SFTP/FTPS 无序列举更是如此。
4. **名字映射。** 远程名字未必能落成本地名字：大小写不敏感 APFS 上的大小写冲突、NFC/NFD、键中的 `//`、`.`/`..` 组件、超长名字、NUL。远程名字直接拼成本地路径有穿越风险，只能拒绝或另行映射，映射又破坏表内的相对引用。
5. **证据。** 本地 Open 验证的是副本，不是远程表；见第 5.4 节的证据边界。

**重新评估：** 在两个条件都满足时，按“目录捕获”另立 ADR，作为存储工具的通用功能，不做成表专属功能，并处理上述 2–4：
- ADR-0242（WP12）采纳了文件级的显式捕获模式，并且其暂存、清理与证据标注已经通过验收；
- owner 要求“下载文件夹”。

### 5.4 与 WP12 显式捕获副本模式的关系；证据边界

**完整设计第 13 节第 369 行：** 任何显式捕获副本模式另行定义，“只能证明捕获产物，不反证传输时原来源未变”。WP12 的设计尚在进行，下面按两种可能分别说明（入库说明：[ADR-0242](../decisions/0242-read-sftp-and-ftps-files-through-bounded-host-captured-copies.md) 采纳的是第二种，即文件级的显式捕获副本，只接受单个普通文件，不含目录或多对象捕获；目录捕获仍按第 5.3 节另立 ADR）：

- **ADR-0242 采纳 live 读取 profile**（守卫式的 SFTP OPEN/READ 或 FTPS REST+RETR）：远程表 Open 仍需表格式计划的范围变化，包括多对象闭包与逐成员见证。WP14 不新增任何东西。
- **ADR-0242 采纳文件级捕获：** 目录或表捕获**不**自动被它覆盖。文件捕获解决“一个对象 → 一个本地副本”；表捕获还要解决闭包、顺序、大小、撕裂与名字映射。建议 WP12 不在文件读取范围内引入目录或多对象捕获。

**任何未来目录捕获的证据边界**（届时写进其 ADR）：
- **能证明：**
  - 每个成员的本地字节等于经认证通道（TLS/SSH）、在 Connection Revision R 下、从定位符 L 收到的字节；
  - 附带服务端报告的 size、mtime 或 ETag，以及协议允许时该成员传输前后的见证；
  - 捕获清单恰好列出已捕获的成员；
  - 本地 Open 的 Revision 是副本目录的本地 FD 见证。
- **不能证明：**
  - 远程表在任一时刻处于某个版本；
  - 列举与复制之间其他成员未变；
  - 副本对任一版本的闭包完整（由本地插件按副本实际内容验证并如实失败）；
  - 新鲜度：副本不会更新，Open Latest 只重读副本。
- **呈现：** Session 与 Document 以副本的本地路径为来源；远程位置只作“未验证的来源说明”（provenance）。副本不是缓存，不按路径复用。

### 5.5 (b) Catalog：不做；未来接入的不变量

**推荐：不做（K0）。** 理由：
1. Catalog 的价值依赖远程表 Open：Catalog 指向 `s3://`、`abfss://`、`gs://`、`hdfs://` 等远程位置，本地表插件无法打开。没有远程 Open 时，Catalog 只能列出名字，这是一个新的产品面（Catalog 浏览器），与 AGENTS 和四个表计划的产品范围冲突。
2. 每种 Catalog 都带来新的协议、凭证类型、信任模型和依赖（第 4.3 节），各自需要依赖、凭证来源、网络可达范围的 ADR，以及新的 Connection 变体与 settings 版本。
3. 必须依赖 Catalog 才正确的场景，主要在读取远程表时出现：Delta catalog-managed 表（`_staged_commits` 未发布提交）、只有 REST 当前指针的 Iceberg 表。依据见 `storage-browser-design-20261029.md:197–200`。现有本地范围不需要 Catalog：Iceberg 用显式 metadata 选择（ADR-0190），Delta 用日志重放。遇到需要 Catalog 的表特性时，本地插件按各表计划失败关闭（**推断**，未逐格式核对）。
4. 最小切片（K1 Glue 列举、K2 Iceberg REST 列举与 loadTable）的成本主要在凭证与端点权限，价值却只有名字；“跳转到已挂载位置”最终仍会落到一个打不开的表。

**未来任何 Catalog ADR 必须满足的不变量（写进 ADR-0244 作为条件，不是实现）：**

- **C1：Catalog 是引用解析器，不是来源权限。**
  - 它返回的逻辑表身份、metadata 位置、存储位置都是不可信数据，只能经 Source Admission，针对用户已配置的 Connection/Mount 重新检查端点、bucket、前缀范围与当前可调用操作。
  - 不得因 Catalog 输出新建或扩大 Connection，不自动挂载。范围外的 scheme 或端点一律拒绝。
- **C2：Catalog 下发的临时凭证、remote signing 与 token exchange 都是新的凭证来源。**
  - 未有修订 ADR-0152 来源清单的 ADR 之前不得接受。
  - 不进入 WebView。Catalog 自身的凭证为 vault-static，只经 native sheet 输入。
- **C3：网络与端点。**
  - Catalog I/O 只在 native Host 或受限角色中进行，使用自己的 Connection 变体、信任记录与预算（获取次数计入每个 Binding 每分钟的共享额度）。
  - WebView 不访问网络，不新增 Tauri capability；CSP 不因此放宽（WebView 从不 fetch）。
  - 服务端下发的配置（Iceberg `/v1/config` 的 overrides、loadTable 的 `config`、重定向）不得改变端点权限、TLS 政策或凭证选择。
- **C4：Catalog 浏览是单独的投影。** 对象是 namespace/table，不伪装成文件路径。复用 ADR-0235 的观察与投递契约，并在 Driver 能力中如实声明排序与完整性依据。
- **C5：Catalog 的当前版本指针只对它所服务的那次 Open 是版本权威。** 目录列举不能替代它；它也不自动推进已打开的 Session（Open Latest 按各格式的语义）。
- **C6：逐个准入。** 每种 Catalog 都要单独的 ADR、依赖采用与 native 验收，并有各自的可调用资格（客户端、服务端、配置、应用四轴）。

## 6. 安全与隐私分析

- **R0 不扩大任何权限：**
  - 没有新请求、新凭证、新端点；
  - 提示中只有 formatId 与 callability，不含路径、名字、定位符或 provider handle；
  - 它透露的信息不超过已显示的列举行（marker 名本身就是可见行）。
- **伪造与误导：**
  - 服务端可以造一个 `_delta_log/` 让目录“看起来像表”。影响仅限提示：不读、不解析、不打开。
  - 通用 marker 名（`metadata`、`schema`）会误报。文案用“布局”而不是“表”，并说明无法打开，以控制误导。
  - 降低误报的根本办法是插件把声明改成多 marker（例如 Iceberg 加 `metadata` 下的文件 marker）。这是插件自己的变更，不在本 lane 范围；而且多组件 marker 会让被动评估失效（见第 5.1 节）。
- **资源：** 证据记录有界（第 7 节），先付费再分配（`fund_lease`）；计算复杂度与变化行数成正比，没有新的后台任务。
- **秘密与日志：** 无变化。提示不写日志。
- **Catalog 与下载副本均未采纳，不引入攻击面。** 若将来采纳，C1–C3 与第 5.3 节第 4 点（名字映射与路径穿越）是必审项。

## 7. 有界性与预算

| 项 | R0 的值 | 依据 |
| --- | --- | --- |
| 额外网络请求、probe、凭证获取、Slice | 0 | 设计约束；B-M1 用请求计数器证明 |
| 每个 lease 的 marker 证据记录 | 不超过“已准入目录规则数 × 每规则 marker 数”，即 32 × 4 = 128 条；每条名字不超过 128 B；当前仓库只有 4 条 | `MAX_WORKER_PLUGINS = 32`、`MAX_RECOGNITION_MARKERS = 4`、`MAX_PATH_COMPONENT_BYTES = 128`（`crates/prisena-format-plugin-contract/src/lib.rs:47、54、61`） |
| 提示中的格式数 | 1..=64（实际不超过已准入格式数） | `MAX_BROWSER_CANDIDATES`（`wire.rs:27`） |
| 编码大小 | 不超过 64 × (128 + 常数) B，计入现有 Status 与 Snapshot 编码上限 | ADR-0235 的 8/64 MiB 结构包络 |
| 维护代价 | 每次投影提交 O(变化行数)，查找用 marker 名的哈希集合；规则版本变化时，对仍驻留的行做一次 O(驻留行数) 重算（Root 驻留上限为提议值 20,000） | `browser.rs:1089–1200` 的 publish 路径 |
| 付费 | 记录与提示从该 lease 的原始观察预留中增长（`fund_lease`），随 lease 退役 | ADR-0238 的观察付费规则 |

R1 的预算见第 5.2 节，届时资格化。

## 8. 失败与恢复

| 情况 | R0 的行为 |
| --- | --- |
| 列举部分完成、覆盖受限、暂停（权限、网络、锁定） | 保留已有的阳性证据；不新增否定；状态区照常显示原因 |
| marker 行回收或被过滤 | 保留提示 |
| 观察到 marker 被撤下（表被删除或改名） | 撤回提示 |
| capability epoch 变化（CapabilityFinding） | 退役旧 epoch 证据，提示撤回，新观察到达后重新建立 |
| Connection/Mount 编辑（D4 Rebinding）、撤销、信任变化 | 撤回提示，与旧代次一起退役 |
| 插件准入变化（规则版本变化） | 按仍驻留的行重算；已回收行上的阳性证据丢失，直到再次观察到 |
| 文档重载 | 旧 lease 全部退役，提示随之消失；新文档重新 observe 后重建 |
| 计算失败（付费失败） | 不发布提示；不影响列举与其他状态（提示是附加项） |

## 9. 验收场景

证据类别：设计正确性 / 协议库证明 / 原生验收 / 性能。四类不能互相替代；Browser Mock 只证明展示。

| ID | 场景 | 必须观察到的结果 | 证据类别 |
| --- | --- | --- | --- |
| B-M1 | 远程目录列举含 `_delta_log`：S3 的 CommonPrefix、SFTP 的目录项、FTPS 的 `type=dir` | 展开后该节点出现 Delta 布局提示，callability 为 `Unsupported`；与同一列举在空规则下相比，HTTP、SSH、FTP 请求数、登录或获取次数完全相同（零额外请求） | 设计正确性（核心单测）；协议库证明（S3 fake 端点、SFTP/FTPS 容器 fixture）；性能（请求计数器）；原生验收 |
| B-M2 | marker 种类不符：`D/_delta_log` 是对象或文件、SFTP symlink、FTPS `type=OS.unix=symlink`、未知种类 | 无提示 | 设计正确性 |
| B-M3 | 同时含 `metadata/` 与 `schema/` | 提示列出 iceberg 与 paimon，不选其一，不提供 Open | 设计正确性；原生验收 |
| B-M4 | marker 在首窗之外、无序来源、覆盖受限、权限暂停 | 无提示，也不出现“非表”；marker 进入观察后提示出现 | 设计正确性（sim + 旁路 journal） |
| B-M5 | 在万项 Delta 根中滚动导致 marker 行被回收；随后服务端撤下 `_delta_log`；Rebinding、Revoked、TrustChanged、capability epoch 或规则版本变化；折叠目录 | 回收时提示保留；撤下时撤回；其余各项按第 8 节撤回或重算；折叠后消失 | 设计正确性；原生验收（折叠/展开） |
| B-M6 | `_DELTA_LOG`、NFC/NFD 变体、非 UTF-8 原始名 | 无提示（严格按原始字节） | 设计正确性 |
| B-M7 | Local Root、HDFS Root、legacy 路径 | 没有 `layoutHint`；Local 行级识别与 Open 不变（回归） | 设计正确性；原生验收（Local 回归） |
| B-M8 | 前端：带提示的节点 | 不出现 Open（双击和 Enter 只做展开或折叠，上下文菜单无 Open）；歧义文案；system/light/dark、最小窗口、键盘与 aria 描述 | 前端测试；浏览器视觉（仅展示）；原生验收 |
| B-M9 | B19 映射：父目录有百万子目录，marker 频繁变化 | 不调度任何 probe 或识别任务；提示维护代价与变化行数成正比；每个 lease 的记录不超过上限且已付费 | 设计正确性；性能（首窗与 publish 耗时对照 WP7 的测量） |
| B-M10 | 伪造 IPC：对 S3、SFTP、FTPS 的目录行带表格式的 `operation_key` 发起 Open（S3 会构造 `RemoteSourceSelection::Table`） | native 拒绝：SFTP 在 `prepare_open` 处拒绝；S3 预计在操作来源权限匹配处拒绝，若现有测试未覆盖则补回归测试；不存在下载或副本路径 | 设计正确性 |
| B-K1 | 仓库中不存在 Catalog | 无 Catalog 的 Connection 变体、settings 版本、vault envelope、命令、依赖或网络端点；`cargo tree` 与 settings union 不变 | 设计正确性（静态检查） |
| B-K2 | 未来 Catalog ADR 的模板（本次不执行） | 范围外位置被拒；无下发凭证；`/v1/config` overrides 不能改写端点；Catalog 指针不推进已打开的 Session | 届时的协议库证明与原生验收 |

## 10. 需要实测的项（由协调者安排；本 lane 未运行）

1. **协议库证明（容器）：** 在 SFTP（OpenSSH）与 FTPS（vsftpd、Pure-FTPd、ProFTPD；入库说明：vsftpd 没有 MLSD，按 ADR-0236 不可浏览，Driver 报 NotQualified，只能作为“没有列举就没有提示”的负例，阳性用例用 Pure-FTPd 与 ProFTPD）的 harness 树中加入 `t/_delta_log/`、`t/metadata/`、`t/schema/`、`t/.hoodie/`、一个指向目录的 symlink `s/_delta_log`，以及大写的 `u/_DELTA_LOG/`。确认 Driver 交付的种类与原始名，并跑通 B-M1、B-M2、B-M6 的端到端单测。注意：容器名与端口固定，避免与其他 Agent 并发。
2. **请求计数（性能）：** 用 WP7/WP9 的 S3 HTTP fake 与 `storage-browser-measurements` 特性，比较同一列举在空规则与真实规则下的请求数与首窗耗时。SFTP/FTPS 用 harness 的服务端计数。
3. **原生验收（owner）：** 在真实或 fake S3、SFTP、FTPS Mount 上展开一个含 `_delta_log/` 的目录：
   - 看到提示与“不可用”说明；
   - 无 Open；
   - 折叠后消失；
   - Mount 根即表根时 Root 标题显示提示；
   - 覆盖 system/light/dark 与最小窗口。

   步骤写进 `docs/LOCAL_ACCEPTANCE.md`。

## 11. 与其他工作的协调

- **WP11b（FTPS 连接，修复轮）：** 改动 `application/recognition.rs`（新增 `Recognizer::Ftps`）、`ftps_source.rs`、`workspace_root.rs`、`reconcile.rs`、`browser.rs`、`policy.rs`、`storageBrowserRows.ts`、`StorageBrowserTree.tsx`、`en.ts` 与 wire 生成文件。**WP14 的实现卡片要等 WP11b 合并之后开工。**
- **WP12（SFTP/FTPS 读取，ADR-0242）：**
  - SFTP/FTPS 文件行的可打开性目前由前端按 transport 判断（`storageBrowserRows.ts:86–94`）。WP12 落地时，宜改为由 native 的 `callability` 驱动，与 R0 的做法一致；由 WP12 负责，WP14 不改文件行的 Open。（入库说明：ADR-0242 选择由 Root 级的 `RemoteRootFacts.fileOpen` 加插件声明的 `capturedCopy` 驱动 Open Copy；协调规则见执行计划第 5.2 节。）
  - 建议 WP12 不在文件读取范围内引入目录或多对象捕获（第 5.4 节）。
- **WP13（有界磁盘索引；入库说明：[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md) 决定暂不做索引，触发后先做不落盘的办法）：** 若改动 `projection.rs`/`reconcile.rs` 的移除路径，与 WP14-2 的移除钩子冲突，需串行或由协调者合并。提示证据不进入磁盘索引；R0 不持久化。
- **WP-F / WP-L（切换默认 / 删除 legacy）：** 共享 `workspace_root.rs`（WP14-2 只改 `RemoteRecognition` 的构造与版本哈希，一处小改动）。R0 只在新路径上存在。
- **HDFS 轨道：** 不受影响；是否在 HDFS 上启用被动提示由 HDFS owner 另行决定。
- **表格式计划：** 不改其 source/profile 边界。R1 与 O3 的触发点就是这些计划自己的远程范围变化。
- **文档所有权：**
  - ADR-0244、`DESIGN_DECISION.md` 索引、`docs/PRODUCT_MAP.md` 延后清单（范围决定）由 WP14-0 落地；
  - `docs/PLUGINS.md` 的 Recognition 一节（说明布局提示不是识别）与 `docs/ARCHITECTURE.md` 的 Storage Browser 子节（实现事实）随实现卡片落地；
  - 执行计划第 1 节矩阵、第 2 节 D11 结论与第 4 节卡片由协调者统一修改。

## 12. 重新评估触发条件

- 某个表插件对某来源获得远程 Open 权限：启动 R1；该格式在该来源上的提示退场。
- ADR-0242 采纳了文件捕获，并且 owner 要求“下载文件夹”：另立“目录捕获”ADR（第 5.3、5.4 节）。
- owner 要求基于 Catalog 的发现，或者某个受支持的表 profile 需要 Catalog 指针（Delta catalog-managed、只有 REST 指针的 Iceberg）：另立 Catalog ADR，满足 C1–C6。
- HDFS 轨道希望在 HDFS 上显示被动提示。
- native 验收发现通用 marker 名的误报造成困扰：由插件改用多 marker 声明，或调整文案。

## 13. 参考

- **仓库：**
  - 完整设计第 1、12、13、15、16 节（`docs/research/storage-browser-complete-design-20261029.md`）；
  - 执行计划第 1、2、4、5、8 节；
  - ADR-0152、ADR-0155、ADR-0188、ADR-0189、ADR-0190、ADR-0213、ADR-0214、ADR-0227、ADR-0235、ADR-0238、ADR-0239、ADR-0240；
  - `docs/PLUGINS.md` 的 Recognition 一节；
  - `docs/S3_REMOTE_READING.md`；
  - `docs/TABLE_FORMAT_PLUGIN_PLAN.md`、`docs/PAIMON_PLUGIN_PLAN.md`、`docs/HUDI_PLUGIN_PLAN.md`；
  - `docs/research/storage-browser-design-20261029.md` 第 5 节；
  - `docs/research/storage-browser-layered-architecture-20261029.md` 第 2 节。
- **外部：**
  - AWS S3 ListObjectsV2（prefix、delimiter、max-keys、CommonPrefixes、encoding-type）；
  - SFTP v3（draft-ietf-secsh-filexfer-02：SSH_FXP_LSTAT、SSH_FXP_READDIR、SSH_FX_NO_SUCH_FILE）；
  - RFC 3659（MLST/MLSD 的 `type` fact：`file`/`dir`/`cdir`/`pdir`/`OS.name=type`）；
  - Delta PROTOCOL.md（`_delta_log`、catalog-managed）；
  - Iceberg 表规范与 REST Catalog OpenAPI；
  - Unity Catalog OSS API；
  - AWS Lake Formation `GetTemporaryGlueTableCredentials`。
