# Prisena 插件架构：成熟项目对照研究

研究日期与外部资料访问日期：2026-10-02。本文是设计分析，不是已采纳决策、实现承诺或新的 native acceptance。只使用项目自己的文档、规范与代码作为外部证据；LSP 固定参考 3.17 的既有协议语义，不声称它是最新版本。

## 比较基线

Prisena 当前的插件是**仓库内、随应用一起构建的格式模块**。只有一个 `prisena-default-worker` 二进制，但 Host 按 `--plugin <id>` **为每个插件懒启动一个进程**，同一插件的进程由所有 Window 共享。单二进制不意味着全应用只有一个 Worker 进程。当前产品只有 Parquet；CSV 是开发用的通用扩展证明。[当前插件指南](../PLUGINS.md#what-a-plugin-is)、[ADR-0155](../decisions/0155-simplify-to-one-format-generic-plugin-path.md)

架构已经分开了几种责任：`plugin.json` 声明静态事实；构建配置决定编译选择；adapter 贡献可执行操作及证据；runtime 管 Job、Session、取消、调度和 Query；Host 管准入、授权、进程与 epoch；Workbench 渲染通用 Inspection Document；可选前端只扩展自己的 custom block 和 SQL 默认值。Query 通过 `TableProvider` 接入统一执行器，不要求每个插件再实现 SQL、Run 或结果网格。[插件指南](../PLUGINS.md#the-worker-adapter)、[适配器接口](../../crates/prisena-default-worker/src/adapter.rs)、[已有声明辅助函数](../../crates/prisena-default-worker/src/plugin_support.rs)

因此比较的问题是：**怎样让这个有边界的内部扩展机制更容易正确实现、更容易验证和诊断**。独立安装、市场、跨语言插件、长期二进制兼容、远程 Extension Host 等不属于当前目标，不能把缺少这些功能直接算成架构缺陷。

## 四种参照分别解决什么问题

| 参照 | 官方机制 | 对 Prisena 的有效启发 | 当前不应照搬 |
| --- | --- | --- | --- |
| VS Code Extension API | JSON contribution points、声明兼容范围、懒激活、专用 Extension Host | 声明与实现分离；限制插件可触及的宿主面；给作者一条可执行的开发与测试路径 | Marketplace、任意 Workbench 扩展面、多运行位置 |
| Language Server Protocol | 初始化交换能力、按能力选择动态注册、明确请求/取消/退出语义 | 把“支持”“当前可调用”“这次请求获准”区分清楚；用协议不变量验证生命周期 | 为静态插件引入通用动态方法注册或网络服务器 |
| DuckDB extensions | 内建静态扩展与动态扩展共存；不同 API 有不同兼容策略 | 同仓库模块可以随主程序同步发布；稳定界面应由实际独立发布需求驱动；模板连同测试交付 | 动态库、安装仓库、SQL 自动下载安装扩展 |
| HashiCorp go-plugin / Terraform providers | 子进程 RPC；应用协议版本；高层作者框架与底层协议分层 | 进程隔离与可用性、协议兼容与作者接口分开；复用完整调用链测试 | 独立 provider 分发、重连保活、为本地私有 FD 链路增加 TLS |

表中的外部事实分别来自 [VS Code Extension Manifest](https://code.visualstudio.com/api/references/extension-manifest)、[Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host)、[LSP 3.17 规范源码](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md)、[DuckDB Extensions](https://duckdb.org/docs/current/extensions/overview)、[go-plugin](https://github.com/hashicorp/go-plugin) 和 [Terraform plugin protocol](https://developer.hashicorp.com/terraform/plugin/terraform-plugin-protocol)。下面区分官方事实与本研究推论。

## 1. 兼容性：当前同步构建合理，保证范围应说准确

**外部事实。** VS Code manifest 用 `engines.vscode` 表达宿主兼容范围；Terraform 插件协议的主版本定义兼容边界，次版本采用增量变化，同时向作者提供高层 framework 和底层协议库。[VS Code manifest](https://code.visualstudio.com/api/references/extension-manifest)、[Terraform protocol](https://developer.hashicorp.com/terraform/plugin/terraform-plugin-protocol)

DuckDB 的官方发布文档专门区分 in-tree、stable API 和 unstable API 扩展：仓库内扩展与 DuckDB 同步发布；unstable C++/C API 扩展通常只针对一个 DuckDB 版本；stable C API 扩展可以跨多个版本兼容。因此“成熟插件系统都需要独立 SemVer”与“所有 DuckDB 扩展都必须精确绑定一个版本”都不准确。[DuckDB Release Cycle](https://duckdb.org/docs/current/dev/release_cycle)

**Prisena 现状。** Host/Worker 比较 `BUILD_ID`、协议版本和 catalog；身份哈希的输入是 contract crate 的 `Cargo.toml`、`build.rs`、`src/`、`proto/`，不是整个应用、adapter 源码、锁文件或前端 bundle。[构建说明](../BUILD.md#build-identity)、[实际哈希输入](../../crates/prisena-format-plugin-contract/build.rs)

**推论与建议。** 现在保持同步构建和严格准入是合理的。不要为两个仓库内插件增加兼容矩阵或多版本协商。可以低成本澄清三项保证：协议版本表示协议代际，build identity 检测 contract 源码差异，catalog 一致性约束操作声明；实现的新鲜度仍依赖正确构建与应用重启。若 adapter 实现改变但 contract 与 catalog 不变，单靠现有 identity 不能证明 Host 与 Worker 来自相同应用源码状态。这是保证范围，不等同于建议恢复 receipts 或全文件哈希。

只有出现独立发布的插件或不同引擎编译群组时，才值得重新讨论稳定作者 API、兼容范围、包验证及迁移策略；这与 ADR-0155 的 revisit 条件一致。[ADR-0155 的重新评估条件](../decisions/0155-simplify-to-one-format-generic-plugin-path.md#revisit)

## 2. 声明与实时能力：已有区分应保留，减少作者重复表达

**外部事实。** VS Code contribution points 是 manifest 中的 JSON 声明，扩展通过宿主定义的扩展点提供功能；Extension Host 支持懒加载。LSP 则在初始化中交换能力，动态注册是客户端按具体能力选择支持的机制，服务器不能对同一 document selector 重复静态和动态注册同一能力。[Contribution Points](https://code.visualstudio.com/api/references/contribution-points)、[Extension Host](https://code.visualstudio.com/api/advanced-topics/extension-host)、[LSP 动态能力注册](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_includes/messages/3.17/registerCapability.md)

**Prisena 现状。** 已有 manifest → selected build → `--describe` → Hello 精确 catalog → 带 revision 的 capability directory。识别、渲染、悬停和 Settings 不启动 Worker；目录同步失败时禁用能力，不回退到静态 bundle；Session 请求冻结到其 producer 和 epoch。[准入与实时目录](../PLUGINS.md#native-lifecycle)、[Session 绑定](../PLUGINS.md#sessions)

**推论与建议。** 这里已具备成熟协议的重要分层，无需再发明“动态插件注册”。下一步应减少 adapter 作者在 manifest Function、`contribution()`、operation key 与 `execute()` 分派之间维护同一事实的成本。现有 `function`、`production_operation` 辅助函数已抽走大量公共细节；可在它们之上试验窄的 typed operation builder，让声明与 handler、请求类型、结果类型一起绑定，保留当前生成和准入机制。[现有辅助函数](../../crates/prisena-default-worker/src/plugin_support.rs)、[adapter 接口与组装](../../crates/prisena-default-worker/src/adapter.rs)

成功标准应是：删改一个 handler 或能力时，编译或共同的 conformance 测试马上指出冲突；新增 metadata read 的作者不必理解不相关的 Query profile 和 RPC 细节。不要仅为了消除字符串而建第二套框架，也不要把运行时可用性重新折叠成一个 `enabled` 布尔值。

## 3. 生命周期与隔离：现有设计较完整，真实进程证据最值得补

**外部事实。** go-plugin 通过子进程和 RPC 隔离崩溃，并区分协议版本；其握手教程明确说 magic cookie 主要用于正确使用和友好报错，不是安全特性。LSP 要求取消的请求最终仍返回响应；`shutdown` 与进程 `exit` 分开，以保证关闭响应能到达。[go-plugin 架构](https://github.com/hashicorp/go-plugin)、[握手解释](https://github.com/hashicorp/go-plugin/blob/main/docs/extensive-go-plugin-tutorial.md)、[LSP 取消语义](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/specification.md#cancellation-support-arrow_right-arrow_left)、[LSP shutdown](https://raw.githubusercontent.com/microsoft/language-server-protocol/gh-pages/_includes/messages/3.17/shutdown.md)

**Prisena 现状。** 私有继承 FD、双 lane、nonce、epoch fencing、明确取消终态、submission 去重与退休、Session producer 绑定、进程组回收，以及 Worker 丢失后保留已交付证据，都已经有具体合同。Retry 恢复 Callability，不自动重放 Job、重绑 Session 或再次发布生成物。这些机制解决的问题比简单 `spawn + RPC` 多，不能随意删成一个通用 RPC 客户端。[启动和 epoch](../PLUGINS.md#start-hello-and-epochs)、[Jobs](../PLUGINS.md#jobs-and-events)、[结果与退休](../PLUGINS.md#results-acknowledgement-and-retirement)

**验证差距。** 当前指南明确列出：自动测试使用 in-process runtime 和 scripted fake，没有启动真实 Worker 二进制；多 Window 首次并发、启动阶段取消、lane 丢失后的进程组回收等仍是 native 检查。[当前 checks 及未验证项](../PLUGINS.md#checks)

VS Code 的官方扩展测试运行在专用的真实 Extension Development Host 中。Terraform 当前 acceptance 框架使用本机 Terraform CLI 执行真实生命周期；但其 SDKv2 文档也明确，provider server 可以在 Go 测试进程内部运行，不能据此误称所有 Terraform acceptance 都验证真实独立 provider 进程。[VS Code Testing Extensions](https://code.visualstudio.com/api/working-with-extensions/testing-extension)、[Terraform 当前 acceptance](https://docs.hashicorp.com/terraform/plugin/testing/acceptance-tests)、[SDKv2 进程细节](https://developer.hashicorp.com/terraform/plugin/sdkv2/testing/acceptance-tests)

**建议。** 优先把已有 native smoke 中最危险且可重复的步骤做成可复用驱动：实际 spawn/Hello、故意关闭 lane、关闭 owner 与结果到达竞态、取消 drain、Retry 新 epoch 与旧句柄拒绝。先增强当前本地验收流程，并将适合的协议断言加入已有 in-crate 单元测试；若要新建集成测试 target 或 CI，需要单独改变仓库目前 unit-only 的政策。本研究不建议擅自恢复已移除的测试拓扑。

## 4. 信任与授权：进程、签名、沙箱是不同层

**外部事实。** DuckDB 每次加载检查扩展签名，但扩展仍具有宿主进程同等权限；community 扩展由 DuckDB 集中构建签名，并不意味着官方审查所有代码。VS Code Workspace Trust 则处理打开工作区可能引发的代码执行，由宿主集中提供 restricted mode 和受限功能声明。[DuckDB Securing Extensions](https://duckdb.org/docs/current/operations_manual/securing_duckdb/securing_extensions)、[VS Code Workspace Trust](https://code.visualstudio.com/api/extension-guides/workspace-trust)

**Prisena 现状。** 文档已经明确进程隔离不是 OS sandbox；custom renderer 与 Workbench 同一 WebView。Host 授权 source/output，Worker 执行 containment、revision 和 read fence，凭证按 Job 从原 Session 绑定获取，前端不能任意传路径。这是受信代码的权限纪律，不能证明恶意 adapter 不能绕过接口调用系统 API。[权限和 bounds](../PLUGINS.md#bounds-and-authority)、[前端扩展约束](../PLUGINS.md#the-frontend-contribution)、[构建非保证项](../BUILD.md#not-verified)

**推论与建议。** 当前无需复制扩展商店的签名链，也无需把 nonce 或 build identity 升格为安全边界。继续由 Host/runtime 集中处理敏感能力；让新增 adapter 的审查和测试明确证明其所有 source I/O 经过已有 gate。若将来运行第三方代码，须整体重新审视前后端执行隔离、凭证可见面和 macOS 沙箱；只给包加签名不足以完成该转换。

## 5. 作者体验与测试：从“有一份指南”走向“能执行的合同”

**外部事实。** DuckDB 官方 extension template 包含编译入口、示例扩展、SQL 测试与 `make test`，并提供命名初始化脚本。Terraform provider framework 替作者处理大部分 server 实现和握手细节。VS Code 脚手架自带真实宿主测试入口。[DuckDB extension-template](https://github.com/duckdb/extension-template)、[Terraform provider servers](https://developer.hashicorp.com/terraform/plugin/framework/provider-servers)、[VS Code tests](https://code.visualstudio.com/api/working-with-extensions/testing-extension)

**Prisena 现状。** CSV 已给出无自定义前端的真实范例；生成器、wire validators、类型负例、import gate、selection gate、recorded payload 测试与 Host API 测试都已存在，不应把它描述成“缺 SDK、缺测试”。但作者仍需要穿行声明、feature、adapter、build config、Document、记录和若干 checks。[新增格式步骤](../PLUGINS.md#how-to-add-a-format)、[已有 checks](../PLUGINS.md#checks)

**建议。** 将现有辅助模块与检查包装成一个轻量的作者工作流，而不是抽成新的公开包：

1. 保持 CSV 为最小可运行例子；从它生成 disposable fixture 或 adapter 骨架，避免增加第三个常驻仓库插件。
2. 提供按插件选择的本地诊断入口，聚合 manifest、生成漂移、catalog、selection、wire 和样例 Document 结果，给出已经存在的精确修复命令。
3. 从现有 Host API 与 Document 测试提炼共同 conformance 用例。按能力自动选择 Open/retained/live/Query/Generate 的断言，格式特有事实仍由 adapter 自己测试。
4. 将文档里难以机械验证的义务变成故障用例：重复 release 幂等、非法 Page 引用、源 revision 变化、取消不发布 Session、结果超限、owner 消失后不安装结果。

这是降低作者认知成本的推论，尚未量化收益。应先用 disposable capability subset 插件试做一轮，记录需要改动的共享文件数、手写重复声明数、首个可显示 Document 的步骤数，再决定是否继续抽象。

## 建议顺序与停止条件

| 优先级 | 建议 | 可验收结果 | 停止扩张的界线 |
| --- | --- | --- | --- |
| 先做 | 共同 conformance 用例 + 可重复 native lifecycle smoke | 已文档化的故障边界有确定重现与断言 | 保留当前测试政策，不默认增建 CI 或独立 integration target |
| 先做 | 明确 identity、catalog、构建新鲜度分别保证什么 | 文档与诊断不会把 contract identity 解释成完整制品一致性 | 不恢复 receipts 或每次启动哈希整个 Worker |
| 后做 | 窄 typed operation builder 与按插件诊断入口 | 新增操作更少重复事实，错误更早且定位具体 | 若只移动样板而没减少作者步骤，停止抽象 |
| 按数据决定 | 启动、Job、result retention 的测量与资源归属 | 能区分进程启动、排队、执行、桥接与 retained bytes | 已有 trace 先复用，不先建立遥测平台 |
| 暂缓 | 独立版本、动态加载、市场、第三方 sandbox | 仅在独立发布或不受信代码成为明确目标后定义 | 当前两个仓库内插件不足以支持这些复杂度 |

本研究的总体判断是：ADR-0155 的收敛方向与成熟项目对仓库内扩展的取舍一致。当前更有价值的投资是让现有边界能被作者轻松遵守、被故障测试直接证明，并让诊断准确表达保证范围。不是以外部生态规模为目标增加插件机制。

## 研究边界

本次读取当前 `PLUGINS.md`、`BUILD.md`、ADR-0155，以及 adapter、声明 helper 和 identity 生成代码；没有运行 native app、性能基准或自动化测试。因此上文对外部项目的描述是来源事实，对 Prisena 的建议是设计推论。真实故障是否存在、优化收益多少，需要针对性代码审查和实验，不能由架构类比单独证明。
