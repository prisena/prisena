# Prisena 前端设计统一迁移方案

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

> **状态：已执行完毕。** 本文写于迁移开始前，描述的是当时的现状与计划，保留作为决策记录。
> 下面各阶段均已落地并验证（`tsc` 干净、`vite build` 干净、763 项测试通过）。
> 执行期间对本文的三处结论做了修正，理由见 git 历史：
> `.ghost-button` 未换成 `DataActionButton`（stored-payload 按钮不读取数据，且 ORC stream 页已有一个 introspect 按钮，换了会重复）；
> Coverage 列被移除的真正理由是它渲染的是页级属性而非行级属性；
> `PaimonInspectorActions` 未扩展，改为并列的 `PaimonAccountDrills`，因为前者的实例在 `App.tsx` 构造。
> 迁移后经三视角终检发现并修复了 22 项问题，其中含一个正确性 bug（账目表派生列会把某行的值渲染成另一行的 missing 标签）。

## 迁移后补充：Paimon 信息架构收敛（2026-08-25）

视觉 anatomy 统一不等于领域层级照搬 Parquet。Paimon 打开的是 Table
Format Target；内部 Current Revision Account 仍是证据所有者，而用户看到的
immutable scope 统一命名为 Bound Revision。最终采用一份 evidence graph 和
多种一致投影：

```text
Paimon table
├─ Bound Revision
│  ├─ Current state
│  │  ├─ Data file membership
│  │  │  └─ Data File Identity → format-native physical structure
│  │  ├─ Physical layout
│  │  │  └─ Partition Identity
│  │  │     └─ Bucket Coordinate
│  │  │        ↪ Reveal Data File Identity
│  │  ├─ Changelog artifacts
│  │  └─ Table indexes
│  └─ Metadata lineage
│     ├─ Snapshot metadata
│     ├─ Bound schema
│     └─ Manifest occurrences
│        └─ Base / Delta / Changelog Manifest List
│           └─ Occurrence → Shared artifact → Entry occurrence
│              ↪ Reveal Data File Identity
└─ Query

Application Quick Access
└─ Paimon reader support
```

- Overview 先回答表身份，再以一个可进入的 Bound Revision surface 包住四个
  头条读数，以及 Current state / Metadata lineage 两组紧凑任务入口；它不复制
  各 Account 的证据内容。
- Outline、Quick Navigation、Breadcrumb 和 Overview 共用稳定 destination、
  View、Route 与 typed relation 描述，但各自投影适合当前任务：Outline 持有
  lazy evidence address tree；Quick Navigation 只放稳定入口和当前 trace；
  Breadcrumb 保持紧凑，不把纯分组标题当作身份。
- Snapshot metadata 与 Bound schema 是 Metadata lineage 的 authoritative
  roots；Manifest List、Occurrence、Shared Artifact 和 Entry Occurrence 保留
  各自语义，不再把 Manifest 文件名和 Data File Identity 混为一层。
- Bound Revision landing 只呈现绑定状态、两个 View 的 Account
  availability/count 和 causal limits。Section provenance 留在具体证据页。
- Physical Artifact Capability 是 build/dependency 事实，不是某个 Revision
  的 metadata，独立为 Quick Access 中的 Paimon reader support 页面，不进入
  table Outline。
- `dataFileCount` 明确采用 merged active-identity 口径；Data File identities
  页面仍保留 active/inactive/conflict 的完整审计集合，并明确显示当前窗口的
  membership 分解。
- Layout Account 分别报告 Partition Identity 与 Bucket Coordinate population；
  UI 层级固定为 `Physical layout → Partition Identity → Bucket Coordinate`。
  Bucket 下的 Data File 是显式 Reveal 链接，canonical identity 仍归 Data file
  membership 所有。
- `paimonInformationArchitecture.ts` 是稳定 View/destination 词汇 seam；
  `projectInspectionNavigation` 是 Outline 的 lazy adapter，Quick Navigation
  从中只筛稳定入口和当前 trace；`routeForPaimon*` builders 继续单独拥有 Route
  构造。

---

## 1. 现状总览（迁移前）

| 区域 | 评级 | 一句话理由 |
|---|---|---|
| Parquet (`src/components/parquet/*`) | ✅ 已对齐 | 契约的参考实现本身；anatomy、证据模型、i18n、a11y 均为基准 |
| CSV (`src/components/csv/CsvStructureViews.tsx`) | ✅ 已对齐 | 新设计的最小合规样例，`csv-overview-panel` 是无样式命名空间类的标杆 |
| ORC (`src/components/orc/*`) | 🟡 大体对齐 | 骨架完全合规；偏差集中在语义渲染层（raw Tag/chips 绕过 StorageSemantics）与一个真实功能缺口（OrcPhysicalEntriesView 缺 Pager） |
| Avro (`src/components/avro/*`) | 🟡 大体对齐 | 骨架合规；codec/schema kind 绕过 StorageSemantics、一处硬编码文案、`.ghost-button`/`raw-evidence-block` 样式依赖问题 |
| Paimon 结构页 (`PaimonStructureViews.tsx`) | 🟡 大体对齐 | 核心机制（证据模型、表格、回调）合规，但边缘偏差多：10 指标 KPI 条、SectionTitle 最后消费者、手写 schema 卡片网格、一整块无路由引用的死代码 |
| Paimon current-revision (`PaimonCurrentRevisionViews.tsx`) | 🔴 旧设计 | 外壳（native-detail-page/Panel/Pager）合规，但全文件零 StructureLedger/VirtualTable/DrillLink；证据面全部手写 `<dl>`/`role="table"` div，硬编码英文模板字符串，路由构造内嵌在视图 |
| Workbench 数据视图 (`SessionRoute.tsx` 等) | 🟠 混用 | Tool views 四件套合规；但 SessionRoute 内联页是仓库最后的 DefinitionRows 据点，RunSummary 手写 KPI 条+入口卡网格 |
| Workbench 导航与上下文 chrome | 🟡 大体对齐 | 图标/tone/回调纪律良好；问题是 Avro/CSV 面包屑硬编码英文、targetKind→icon 映射三份不一致副本、ActiveDataContextRail 的手写 `<dl>` 事实列表 |
| Query (`QueryViews.tsx`) | 🟡 大体对齐 | 工具面定位正确、核心原语用对；仅 ArrowPanel 三列手写数字列、模板字符串 shape、UnavailablePanel 临时空状态等局部问题 |
| 样式表 (`src/styles/*`) | 🟠 混用 | tokens/panels/table 核心词汇合规（仅少量死选择器与字面色）；`paimon.css` 是唯一格式命名样式表，且困住了 Parquet/Avro/ORC 都依赖的共享类，当前无法直接删除 |

---

## 2. 新旧组件清单

### 现行原语（canonical）

| 原语 | 职责 | 当前消费者 |
|---|---|---|
| `StructureLedger` + `structureEvidence.ts` | 分组证据表（typed EvidenceGroup/Row/Value） | parquet ×2、csv、orc、avro、paimon 结构页（**PaimonCurrentRevisionViews 为 0**） |
| `OverviewMetricStrip` | 4 指标条 + action overlay | 全部 5 个格式 overview（Paimon 违规塞了 10 个） |
| `TargetHeader` | 格式无关身份带 | 全部 5 个格式 overview |
| `VirtualTable` + `evidenceColumns` + `Pager` + `EvidenceCellValue` | 表格页 | parquet ×3、orc ×2、avro、paimon 结构页、query、plan ×3、SessionRoute |
| `DrillLink` | 表内下钻 | parquet ×2、orc、avro、paimon 结构页（current-revision、SessionRoute 手写按钮绕过） |
| `StorageSemantics`（TypeTag/CodecTag/EncodingTag/Summary）、`CompressionRatioIndicator`、`SortingDirectionLabel` | 域值渲染 | parquet 全量；orc/avro 部分绕过（见问题 6） |
| `Panel`（角色收窄：只框表格与工具） | 表格/工具外壳 | 全仓（Paimon snapshot 页误用于框 ledger） |
| `WorkbenchIcon`/`Glyphs`、`DataActionButton`、`Spinner`(.loading-label)、`OverviewDetailCard`、`ParquetDetailSurface`、`EvidencePath` | 图标/动作/状态/详情卡 | parquet 全量；其余局部绕过 |

### 遗留原语与替代

| 遗留物 | 现存用量 | 替代 |
|---|---|---|
| `DefinitionRows` | 仅 `SessionRoute.tsx`（SchemaFieldPage 1 处 + QueryScanAccountPanel 3 分支） | `StructureLedger` typed rows；迁完即删 `src/components/primitives/DefinitionRows.tsx` 与 `.definition-rows` CSS |
| `SectionTitle` | 仅 `PaimonStructureViews.tsx`（PaimonDataFilePanel） | Panel header / ledger group title / detail-surface kicker；迁完删原语与 `.section-title` |
| 手写 `<dl>` / `role="table"` div 证据面 | `PaimonCurrentRevisionViews.tsx`（account ledger、capability grid、3 个 dl panel）、`ActiveEvidenceView.tsx`、`ActiveDataContextRail.tsx` | `StructureLedger` / `VirtualTable+evidenceColumns`；rail 类至少改用 typed `EvidenceValue` + 共享 cell renderer |
| `.ghost-button`（定义在 paimon.css） | avro、orc、paimon ×2 共 4 个文件跨格式依赖 | 提升到 `panels.css` 或统一换 `DataActionButton`（见 §5 决策 3） |
| 手写分页表外壳 `AvroPagedTable`/`OrcPagedTable` | 两份字节等价副本 | 抽为 `src/components/table/PagedEvidenceTable` |
| `OrcPage<T>` 类型被 Avro 借用 | `types.ts` + avro/orc 视图 | 改名 `BoundedPage<T>`（迁移期 alias `OrcPage`） |
| 字面字符图标（`⌘ ⌁ → ▷ › ✓ ∅`） | SessionRoute、PaneNavigation、QueryViews、PaimonStructureViews | `WorkbenchIcon`/`Glyphs` 命名标记 |
| 死代码：`PaimonManifestTable`/`PaimonManifestEntryTable`/`PaimonDataFilePanel`/`DrillInState` | 无应用路由引用，仅 1 个测试引用 | 确认 Account 路径覆盖后整体删除（见 §5 决策 1） |
| 死 CSS：`.segmented`/`.empty-source`/`.overview-details`（panels.css）、`.detail-inspector__section*`（workbench.css）、`.path-cell`/`.stats-range`（table.css）、`.session-root-bar__context`（panes.css）、`.preview-scope-trail*`（explorer.css） | 零组件引用 | 直接删除 |

---

## 3. 主要问题（按严重度排序，已去重合并）

### P1 — PaimonCurrentRevisionViews 证据面整体偏离证据模型
`src/components/paimon/PaimonCurrentRevisionViews.tsx:322-426`（account ledger）、`447-666`（三个 `<dl>` panel）、`163-200`（capability grid）；配套 CSS `src/styles/paimon.css:75-102, 116-131, 140-158`。
五列 `role="table"` div 表格、sticky header、移动端卡片折叠、`::before` 伪表头 —— 完整重造了 VirtualTable/StructureLedger 已提供的一切；counts/bytes/references 被拼进单个 `<code>` 字符串。
**修法**：account/capability 列表重建为 `Panel(flush, surface="metadata")` + `VirtualTable` + `evidenceColumns`（number/bytes/code 列 + DrillLink）；三个身份/occurrence panel 改为 StructureLedger group（code/count/bytes/missing/rendered typed rows）；随后删除对应 CSS 块。

### P2 — PaimonCurrentRevisionViews i18n 崩坏
同文件 `792-1022`（rowsForPaimonAccountPage 硬编码英文："entries"、"Manifest claim"、"Reveal identity"、"structure ready" 等十余处，原始数字模板字符串）；`87-131, 296-301, 1085-1090`（raw enum 直出：origin/status/coverage/support，" · " 手工拼接）；membership 同文件内一半走 `t()` 一半直出。
**修法**：给 helper 传入 `t`/`formats`（类型 `ReturnType<typeof useI18n>["t"|"formats"]`），补 `paimon.origin.*`/`paimon.coverage.*`/`paimon.support.*`/`paimon.sectionStatus.*` 枚举键（复用现有 `paimon.membership.*` 模式）；复合行改参数化 t() 键；更佳做法是让 helper 直接返回 typed EvidenceValue。

### P3 — 视图内嵌路由知识（契约的导航倒置被破坏）
`PaimonCurrentRevisionViews.tsx:16-19, 803-1021, 1062-1079` 导入 `paimonRoute`/`routeForPaimonDataFileIdentity` 并在 onActivate 里构造 InspectionRoute（含嵌套 accountRequest payload）。
**修法**：路由构造移入 workbench/navigation 层（扩展 PaimonInspectorActions：`openManifest`/`openManifestEntry`/`openPartition`/`openIndexEntry` 等回调），视图只调回调；删除视图文件中的 route 导入。

### P4 — paimon.css 必须解散，但当前删不掉
`src/styles/paimon.css` 全文件（158 行）。三类问题合并：① 困住跨格式共享类 —— `.ghost-button`(43-44) 被 avro/orc 消费、`.physical-rows-notice`(45-47) 被 ParquetPageViews 消费、`.tag-row`/`.retained-json-status`/`.drill-in-state` 只此一家；② 重造共享原语 —— `.paimon-field-grid/card`(6-20) 逐行复制 table.css 的 column-chunk-card、`.paimon-overview-metric-strip`(134-139) 覆写 kpi-strip 成 5 列、`.paimon-current-heading/kicker/evidence-spine`(48-59) 重造页头、三个自制警告带(21-25, 45-47, 81-82) 重造 notice-row；③ 字面色 box-shadow(7) 与 4 次重复的 mono 字体栈。
**修法**：先把共享类提升到 `panels.css`（保持 styles.css 导入顺序的级联位置）；随视图迁移逐块删除重造规则；终态为整个文件删除，Paimon 视图只留无样式命名空间类（对齐 CSV）。

### P5 — SessionRoute 是 DefinitionRows 的最后据点
`src/components/workbench/SessionRoute.tsx:1580-1637`（SchemaFieldPage）与 `1729-1812`（QueryScanAccountPanel 三分支）。行内容全部是 typed 证据形状：path=code、类型=rendered+StorageTypeTag、fieldId=`?? "—"` 应为 missing、capacity=`${a} / ${b}` 模板拼接应为 count+of。附带：SchemaFieldPage 同页重复打印 repetition（1595 与 1605），子字段列表手写下钻按钮+字面 `›`（1618-1631）应走 DrillLink。
**修法**：两处迁移为 native-detail-page + 单 group StructureLedger；子字段下钻改 DrillLink（带命名目的地的 aria-label）；随后删除 `DefinitionRows.tsx` 与 `.definition-rows` 规则（panels.css:98-101）。

### P6 — 域值绕过 StorageSemantics（跨 4 个文件的同根问题）
- `OrcStructureViews.tsx:466` encoding 用 raw `<Tag tone="accent">`；`304, 482, 485` codec/type kind/encoding 用 chips；
- `AvroStructureViews.tsx:186, 273, 411` codec 三处 chips；`306` schema node kind 用 raw Tag；
- `ActiveDataContextRail.tsx:230-236` ORC stream kind 未翻译地塞进 raw Tag；
- `PaimonCurrentRevisionViews.tsx:378, 892` provenance/fileFormat 用 raw Tag；`PaimonStructureViews.tsx:844-861` entry kind 用健康色调 Tag（delete=warning）且 fileFormat 相邻两页表示法不一致。
**修法**：统一走 `StorageCodecTag`/`StorageTypeTag`/`StorageEncodingTag`/`StorageCodecEncodingSummary`（rendered 值 + 必填 label）；ORC stream kind 仿 `ParquetPageKindBadge` 新建 `OrcStreamKindBadge` + `orcStreamKindLabel(t)`，供结构页与 context rail 共用；entry kind 改中性分类 Tag，warning 只留给真判断。

### P7 — ORC OrcPhysicalEntriesView 分页数据不可达（唯一的真实功能缺口）
`src/components/orc/OrcPhysicalEntriesView.tsx:46-72`：`storageEntries` 是分页数据且副标题显示了区间，但 Panel actions 无 Pager、无翻页回调 —— 首窗之外的条目无法访问且无截断提示。`OrcInspectorActions.introspectOrcStream(stripe, stream, offset?)` 已支持 offset。
**修法**：加 `onPageChange` prop 接 introspectOrcStream(offset)，`page.total > page.limit` 时在 actions 渲染 Pager（i18n 键的前/后标签），照抄 ParquetPageTable 模式；顺手把 `adaptive-data-panel` 改为 `height === "fill"` 条件。

### P8 — Paimon overview 10 指标违反 4 指标 anatomy
`PaimonStructureViews.tsx:84-220` + `paimon.css:134-139`。10 个指标里 6 个实为 Account 分区导航入口，两个共享同一 action；格式 CSS 把共享 kpi-strip 重塑为 5×2 网格。
**修法**：裁到 ~4 个头条指标（snapshot、records、data files、declared bytes，compact 值 + 精确 detail），分区入口移入 StructureLedger 行下钻或 current-revision 页的 Account 区（它们本就重复）；删除 kpi-strip 覆写。与 §5 决策 2 联动。

### P9 — 死代码与死 CSS 清理
- `PaimonStructureViews.tsx:732-1087`：PaimonManifestTable/PaimonManifestEntryTable/PaimonDataFilePanel/DrillInState/range() 无应用调用点（SessionRoute 只导入 Overview/Schema/Snapshot 三件），仅 `tests/structure-ledger.test.tsx:197` 引用 —— 与 current-revision Account 页平行的死 UI，拖着 SectionTitle、drill-in-state、ghost-button 不死；
- 死选择器：`panels.css:92-94, 115-119, 209`、`workbench.css:29-36`、`table.css:94-98`、`panes.css:93-97`、`explorer.css:305-310`（preview-scope-trail，需同步改 `tests/vscode-shell-visual-contract.test.ts`）。
**修法**：确认覆盖（§5 决策 1）后整删组件+CSS+迁移测试；死选择器直接删。

### P10 — 警告呈现不合规（三种自制警告带 vs notice-row）
- `OrcStructureViews.tsx:543`：stream warnings 只报 count，警告文本全仓无处渲染；
- `PaimonStructureViews.tsx:352-393`：ContainmentNotice 用整个 Panel + 自制 `<ul>`，warning Tag 是唯一信号，无 WarningGlyph；
- `PaimonCurrentRevisionViews.tsx:203-208, 501, 549, 663` + `paimon.css:21-25, 45-47, 81-82`：三套自制左边框警告带。
**修法**：overview 层统一 `.notice-row` + `WarningGlyph`；表格/详情层用 `parquet-evidence-warnings` 式 `<details>` 列出警告文本（count 作 summary）；删自制 CSS。

### P11 — 加载/错误状态语义漂移（全仓约 10 处同根）
无 Spinner 的加载态：`AvroStructureViews.tsx:289-291, 429-434`、`PaimonStructureViews.tsx:565-580`、`PaimonCurrentRevisionViews.tsx:53-75, 245-257, 427-431, 700`、`SessionRoute.tsx:1830-1837`（MissingRoute，且 Panel 标题硬编码 file.nativeStructure）；role 错配：avro/orc 借 `preview-tool-surface__state is-error` 却标 `role="status"`（AvroStructureViews:390-395、OrcStructureViews:582-587）；`PreviewToolView:24-60`/`RunResultToolView:15-22`/`ActiveEvidenceView:26-31` 的 aria-label 挂在无 role 的 div 上，ActiveEvidenceView:67-69 错误无 `role="alert"`；`QueryViews.tsx:240-242` UnavailablePanel 无 role 且 `∅` 未 aria-hidden。
**修法**：统一模式 —— 加载 = `role="status"` + `.loading-label` 内 `Spinner`（或 WorkbenchLoadingState）；错误 = `role="alert"` + `page-detail-state is-error` 家族（不再借 preview-tool 类）；空态 = `role="status"`；MissingRoute 换 WorkbenchLoadingState 并由调用方传标题。

### P12 — 跨格式重复代码收编
`AvroPagedTable`(AvroStructureViews:471-526) 与 `OrcPagedTable`(OrcStructureViews:561-593) 签名逐项相同 → 抽 `src/components/table/PagedEvidenceTable`；`base64ToHex` 两份逐字副本（Avro:528-536、Orc:595-603）→ 移到 ByteSampleView 旁共享；`OrcPage<T>` 被 Avro 借用（AvroStructureViews:10 等）→ `types.ts` 改名 `BoundedPage<T>` 并 alias；`QueryViews.tsx` 与 PaimonStructureViews 共用的 `∅` UnavailablePanel 若保留则抽原语。

### P13 — Chrome 图标/tone 词汇漂移
- `PaneNavigation.tsx:471-497`：breadcrumbIcon 的 file case 让 ORC/Avro/CSV 源 crumb 渲染 Parquet 徽标；targetKind→icon 映射存在三份手写副本（TabGlyph:352-365、outline fallback、TargetHeader 私有 map）→ 导出共享 `targetKindIcon` map；
- `InspectionSessionOutline.tsx:110-121`：无路由行靠 `id.includes("schema")` 子串猜 icon/tone → 让 `projectInspectionOutline` 在 InspectionOutlineRow 上携带显式 typed visual 字段；
- snapshot 三种表示（PaneNavigation:806-808 tone "file" vs outline `{snapshot, manifest}` vs ledger `is-snapshot`）、"column-chunk" vs "column" 命名分裂、`layout-modes.css:108-112` scope-trail 与面包屑同 tone 不同 token、死 tone "introspect"(383-398)、字面 `✓`(133) → 统一到 ledger 词汇与 `--level-*` token。
（ParquetScopeTrail 与 Breadcrumbs 的合并作为可选后续，见 §5 决策 5。）

### P14 — 零散 i18n/格式化违规清扫（单点小修，合并为一次 sweep）
- `PaneNavigation.tsx:615-639, 1157-1173`：Avro crumb 硬编码 `Block ${n}` 且 fallback 直出路由 id "blocks"（`avro.blockLabel` 已存在）；CSV crumb 硬编码 "Read Contract"（`csv.readContract` 已存在）；tab tooltip 模板拼接(235-242)；
- `AvroStructureViews.tsx:185`：硬编码 "Avro OCF"；`284`：loading 误用 missing kind、Retained 误用 positive status（应为中性 text）；
- `OrcStructureViews.tsx:589-593`：`toLocaleString` 与 `${precision} / ${scale}`；`195-201`：rows 指标 detail 丢失精确值；`300-303`：formatVersion 空值应为 missing kind；
- `QueryViews.tsx:204-212`：partition/sequence/nulls 三列改 `column.number()`；`207`：`${rows} × ${columns}` 模板；`143 vs 223`：bounded-capture 两种 tone；`172`：按序号 end 对齐；`109-121`：status-light 无 aria-hidden/role；
- `ActiveEvidenceView.tsx:62-65`：raw `ui.busy` token 直出给用户（SessionRoute:264-276 已有映射可抽取复用）；
- `ActiveDataContextRail.tsx:332-343, 360-434`：` / ` 模板拼接、字面 "—" 占位、ad-hoc `<code>` → typed EvidenceValue + 参数化键；
- `PaimonStructureViews.tsx:1089-1093, 64, 111, 411`：range() 模板与 "—"/"?"/"∅" 占位。

### P15 — 共享 token 缺口
`tokens.css:18-23`：无 `--font-mono`（mono 栈全仓手写 ~30 次）、2xs/xs 与 sm/md 步长重复；`table.css:56` + `paimon.css:7`：字面 `rgba(0,0,0,.04)` 阴影 → 新增 `--shadow-card`；`panes.css:63-67`：ORC/Avro/CSV tab 图标借用 `--icon-parquet` → 补 `--icon-orc/avro/csv`；顺带抽通用 evidence-card 家族（`--card-tone` 参数化）供 column-chunk-card 与 Paimon field card（若保留卡片形态）共用。

---

## 4. 迁移方案

> **WIP 提示**：`paimon` 分支有未提交改动，涉及 `PaimonCurrentRevisionViews.tsx`、`PaimonStructureViews.tsx`、`PaneNavigation.tsx`、`inspectionNavigationLabels.ts`、`inspectionNavigationModel.ts`、`inspectionOutlineModel.ts`、`en.ts`、`paimon.css`、`types.ts` 及 7 个测试文件。下面每个触及 WIP 文件的任务都已标注 **[WIP]**。建议开工前先把当前 WIP 提交或 stash 出干净基线；阶段 1 特意安排为几乎不碰 WIP 文件，可与 Paimon WIP 并行推进。

### 阶段 0 — 共享底座（先于一切页面迁移落地）

1. **CSS 共享类搬家** [WIP: paimon.css]：将 `.ghost-button`、`.physical-rows-notice`、`.tag-row`、`.retained-json-status`、`.drill-in-state`、`.containment-rejections` 从 `src/styles/paimon.css` 移入 `src/styles/panels.css`（保持 styles.css 导入顺序）。这是纯搬移，先解除 Avro/ORC/Parquet 对 paimon.css 的依赖。
2. **token 补齐**：`src/styles/tokens.css` 新增 `--font-mono`、`--shadow-card`、`--icon-orc/--icon-avro/--icon-csv`（两主题）；`src/styles/panes.css:63-67` 改引用新 icon token；`src/styles/table.css:56` 改用 `--shadow-card`。（字面 mono 栈的全量清扫可放阶段 5。）
3. **表格原语抽取**：新建 `src/components/table/PagedEvidenceTable.tsx`（以 OrcPagedTable 为蓝本）；`base64ToHex` 抽到共享模块（ByteSampleView 旁）。
4. **类型改名** [WIP: types.ts]：`src/types.ts` 中 `OrcPage<T>` → `BoundedPage<T>`，保留 `export type OrcPage = BoundedPage` alias。
5. **共享 icon map**：从 `TargetHeader.tsx` 导出（或移到 WorkbenchIcon 旁）`targetKindIcon: Record<TargetKind, WorkbenchIconName>`。
6. **死 CSS 删除**：`panels.css:92-94, 115-119, 209`、`workbench.css:29-36`、`table.css:94-98`（`.document-icon` 从共享选择器摘除）、`panes.css:93-97`、`explorer.css:305-310`；同步更新 `tests/vscode-shell-visual-contract.test.ts` [WIP] 改断言 `parquet-scope-trail` 家族。

### 阶段 1 — ORC / Avro / Query 修正（不碰 Paimon WIP，可并行）

**ORC**（`src/components/orc/OrcStructureViews.tsx`、`OrcPhysicalEntriesView.tsx`）：
1. OrcPhysicalEntriesView 接 `onPageChange`（introspectOrcStream offset）+ Pager；`adaptive-data-panel` 改条件（P7）。
2. StorageSemantics 替换：行 466 → StorageEncodingTag；304 → rendered+StorageCodecTag；482/485 → StorageTypeTag/StorageEncodingTag（P6）。
3. 新建 `OrcStreamKindBadge` + `orcStreamKindLabel(t)`；section 走 `orc.sectionIndex/sectionData` 键（P6，供阶段 2 的 ContextRail 复用）。
4. stream warnings 加 `parquet-evidence-warnings` 式 `<details>`（P10）。
5. 小修：rows 指标 detail 用 `formats.number`；formatVersion 空值改 missing；typeShape 接收 formats；missing-evidence 状态改 page-detail-state 家族并统一 role；嵌套 native-detail-page 拆掉；stored-payload 按钮按 §5 决策 3 处理；OrcPagedTable 换 PagedEvidenceTable。
6. `src/i18n/en.ts` [WIP] 补 orc.* 新键。

**Avro**（`src/components/avro/AvroStructureViews.tsx`）：
1. codec 三处 → rendered+StorageCodecTag；schema kind 列 → StorageTypeTag（P6）。
2. stored-payload 按钮按 §5 决策 3；`raw-evidence-block` 补入 panels.css 或换现有类，loading 分支加 role="status"+Spinner（P11）。
3. "Avro OCF" → `t("avro.containerValue")`（en.ts [WIP] 加键）；schemaJson 行改中性 text + 外置 loading；block-detail loading 加 Spinner；missing-block 状态 role/类对齐（P11/P14）。
4. AvroPagedTable 换 PagedEvidenceTable；`OrcPage` 引用改 `BoundedPage`；base64ToHex 改导入共享版（P12）。

**Query**（`src/components/query/QueryViews.tsx`）：
1. partition/sequence/nulls 改 `column.number()`；shape 改 `t("arrow.shapeValue", {rows, columns})`（en.ts [WIP] 加键）。
2. UnavailablePanel 加 role="status"、`∅` 改 Glyphs 标记、Panel 加 surface；status-light 加 aria-hidden + 容器 role="status"；ArrowPanel Tag tone 改 accent；ResultGrid 去掉序号对齐（P14）。

### 阶段 2 — Workbench chrome 与 SessionRoute

**Chrome**：
1. `PaneNavigation.tsx` [WIP]：Avro crumb 改 `t("avro.blockLabel")`/`t("avro.dataBlocks")`，CSV crumb 改 `t("csv.readContract")`；breadcrumbIcon 换共享 targetKindIcon map；snapshot crumb 改 snapshot 图标+对齐 tone；tooltip 改参数化键；`✓` 改 check WorkbenchIcon；删死 tone "introspect"。**注意此文件有未提交的 Paimon layout/changelog crumb WIP（本身合规），改动需 rebase 在其上。**
2. `InspectionSessionOutline.tsx` + `inspectionOutlineModel.ts` [WIP]：InspectionOutlineRow 加显式 typed visual 字段，删子串启发式；tone 命名统一 "column"（或按 §5 决策 5 记录例外）；同步 `tests/inspection-outline-model.test.ts` [WIP]。
3. `ActiveDataContextRail.tsx`：fact 值改 typed EvidenceValue + 共享 cell renderer；ORC stream kind 用阶段 1 的 orcStreamKindLabel；remote 摘要改参数化键；"—" 改 missing。
4. `layout-modes.css:108-112` scope-trail token 对齐 `--level-*`。

**SessionRoute**（`src/components/workbench/SessionRoute.tsx`）：
5. SchemaFieldPage → StructureLedger（去重 repetition，子字段改 DrillLink）（P5）。
6. QueryScanAccountPanel 三分支 → StructureLedger（capacity 用 count+of）；**随后删除 `src/components/primitives/DefinitionRows.tsx` 与 panels.css `.definition-rows`**（P5）。
7. RunSummary → OverviewMetricStrip（4 描述符 + action），删 RunKpi/`run-kpi-strip`/`run-destination-grid`（layout-modes.css:14-25）与字面 glyph（P14 chrome 部分）。
8. MissingRoute → WorkbenchLoadingState + 调用方标题；StoredPayloadRoute 裸按钮修复；ActiveEvidenceView busy 映射抽取复用 + role 修复 + typed facts（P11/P14）。
9. 同步 `tests/inspector-workbench-shell.test.tsx` [WIP]。

### 阶段 3 — Paimon 结构页（全程 [WIP: PaimonStructureViews.tsx, paimon.css, en.ts, 相关测试]）

1. **先做 §5 决策 1**，然后删除死代码块（732-1087：ManifestTable/ManifestEntryTable/DataFilePanel/DrillInState/range()）+ `paimon.css:27-44` 对应规则，`tests/structure-ledger.test.tsx` 改用存活组件。SectionTitle 随之无消费者 → **删除 `src/components/primitives/SectionTitle.tsx` 与 `.section-title`（panels.css:95-97）**。
2. Overview 裁到 4 指标（按 §5 决策 2 的入口去向），删 `.paimon-overview-metric-strip` 覆写；wrapper 加 `paimon-overview-panel` 命名空间类。
3. ContainmentNotice → `.notice-row` + WarningGlyph（细节入 `<details>`），删 `.containment-rejections`。
4. PaimonSnapshotPanel：wrapper 改 `native-detail-page`，去掉包 ledger 的 Panel，保留 RawJsonPanel 作工具 Panel；RawJsonPanel pending 态加 Spinner+role，retry 按钮入控件语法。
5. PaimonSchemaTable 重建为 Panel(flush, surface="metadata") + VirtualTable（id/name/StorageTypeTag/role/nullability），删 `.paimon-field-grid/card`（若 §5 决策 4 之外还想保卡片形态，则用阶段 0 之后的通用 evidence-card 家族）。
6. range()/占位符 i18n 清扫。

### 阶段 4 — Paimon current-revision 重建（最大单体，全程 [WIP: PaimonCurrentRevisionViews.tsx, en.ts, types.ts, paimon.css, inspectionNavigation*.ts, 相关测试]）

1. **路由倒置先行**（P3）：扩展 PaimonInspectorActions 回调，把 route 构造移出视图 —— 这一步独立可测，先落。
2. **i18n 底层**（P2）：`rowsForPaimonAccountPage` 接 t/formats，补枚举键；`tests/paimon-current-revision-*.test.*` [WIP] 同步。
3. **landing 页 anatomy**（按 §5 决策 2 的结论）：native-detail-page + TargetHeader/tonal 头 + 分区入口 + revision 事实 StructureLedger；删 `.paimon-current-heading/kicker/evidence-spine`、`.paimon-account-section__entry`。
4. **account 页**（P1）：div ledger → VirtualTable + evidenceColumns（含 DrillLink、raw-value 动作列）；删 Coverage 冗余列；Pager 加 `total > limit` 门控 + pageWindow 副标题 + pending Spinner；capability grid → VirtualTable 或 ledger group。
5. **三个 dl panel** → StructureLedger groups（P1）；警告/限制带 → notice-row（P10）；加载/空态标准化（P11）。
6. **删除 `src/styles/paimon.css` 整个文件**（此时应只剩空壳），从 styles.css 移除导入。

### 阶段 5 — 收尾

1. mono 字体栈/字面字号全仓清扫到 `--font-mono`（panels/panes/table/workbench.css）。
2. ParquetScopeTrail 与 Breadcrumbs 合并（若 §5 决策 5 通过）。
3. 对照契约 §6 auditor checklist 全量复检；跑全部测试；确认 `grep -r "paimon.css\|DefinitionRows\|SectionTitle\|ghost-button"` 结果符合终态。

**依赖顺序小结**：0 → 1/2 可并行 → 3 → 4 → 5。阶段 3/4 强依赖阶段 0 的 CSS 搬家与阶段 2 的部分共享设施（busy 映射、ledger 迁移经验），且必须与 paimon 分支 WIP 协调（建议先提交 WIP、每阶段小步提交）。

---

## 5. 建议先决定的设计问题

1. **Paimon manifest/data-file 死代码：删除还是复活？** `PaimonStructureViews.tsx:732-1087` 无应用路由引用，功能疑似被 current-revision Account 页取代 —— 但需要你确认 Account 路径是否**完全**覆盖 manifest 列表、manifest entries、data-file 详情三条链路（尤其分支上未提交的 WIP 是否正朝这个方向推进）。答案决定阶段 3 是"整删"还是"按新设计重建后双轨合一"。

2. **current-revision landing 页的目标形态**：契约允许两种详情壳 —— `native-detail-page + StructureLedger` 或 `ParquetDetailSurface` 式 tonal 壳（CSS 审计倾向后者，视图审计倾向前者+TargetHeader+MetricStrip）。且该页有 8 个分区入口，而契约规定 MetricStrip 是 4 个描述符：是 4 指标+分区入口全部下沉到 ledger 行，还是接受一个通用的 `.kpi-strip` 多列 modifier？这同时决定 Paimon overview（P8）6 个导航型指标的去向。

3. **`.ghost-button` 的命运**：提升进 `panels.css` 作为正式控件词汇，还是全部 call site（avro/orc/paimon 共 4 文件）换成 `DataActionButton`？两位审计员各推荐了一种；前者改动小，后者控件语法更统一但需确认 DataActionButton 的视觉密度适合这些内联场景。

4. **rail 类紧凑证据面的深度**：`ActiveEvidenceView` / `ActiveDataContextRail` 是完整迁到 StructureLedger（需要新增 compact modifier），还是只做"typed EvidenceValue + 共享 cell renderer"的轻量改造保留 `<dl>` 外壳？影响阶段 2 任务 3/8 的工作量与是否要给 ledger 增加密度变体。

5. **chrome tone 词汇与双 trail 合并**：是否现在就统一 "column-chunk"→"column" 命名并把 ParquetScopeTrail 合并进 Breadcrumbs 的共享 trail 原语（涉及三处 tone union、两套 CSS 家族与视觉契约测试）？纯一致性收益、无功能影响，可做也可明确推迟 —— 但应现在拍板以免阶段 2 返工。
