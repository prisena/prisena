# 以本地 Parquet 为重点的后端分层审阅

## 2026-09-06 第一轮实现跟进

本节记录第一轮代码落地与验收；后续工作见第二轮跟进，后面的 2026-09-05 评审原文保留历史措辞。原文中的“当前”与行号指向评审时的版本，引用已固定到仓库提交 `422f8d6da6ff4d30294f05db1d1bb2eb0a24364d`，避免 module 抽取后误指别的函数。实现入口从下表的文件与符号阅读。

| 评审关注点 | 本轮实现与当前入口 | 尚未宣称完成的部分 |
| --- | --- | --- |
| Process 预算由 Window 计数 | [`ProcessSessionAdmission::admit` / `PublishedSessionAccount::drop`](../../crates/prisena-core/src/session_admission.rs) 共享计数和 retained-byte ledger；[`publish_open`](../../crates/prisena-core/src/lib.rs) 使用 Open Attempt 的冻结政策，Window 仍各自拥有 Session。close 或 Workbench drop 释放唯一 permit。 | 这是 published Account 准入，不是整个进程的堆内存上限。 |
| Parquet capture 只有外层控制 | [`parquet_open.rs`](../../crates/prisena-core/src/parquet_open.rs) 把 runtime 接入叶子的 [`ParquetCaptureControl`](../../crates/prisena-parquet/src/capture.rs)；本地 Row Group、Column Chunk 和 Page 扫描循环已有 checkpoint，required records 入 Vec 前检查 retained-byte 下界。 | 没有把所有格式和远程 capture 重写为同一框架；单条记录构造和第三方解码的分配仍不由完整 allocator ledger 接管。 |
| core 的 Query 编排过于集中 | [`query_run.rs`](../../crates/prisena-core/src/query_run.rs) 保留共享 Run 生命周期与只读 SQL 政策；[`query_run/parquet.rs`](../../crates/prisena-core/src/query_run/parquet.rs) 分为 source prepare、执行、消费式 final validation。 | [`other_targets.rs`](../../crates/prisena-core/src/query_run/other_targets.rs) 只是迁出其他格式分支，未宣称其他格式已经重构完。 |
| 保留结构与读取来源在一个类型中 | Query 的临时 prepared binding 已将一次操作的步骤集中起来；`ParquetSubject` 仍持有 structure、path、witness 和 live 状态。 | 纯 retained subject/source binding 拆分、导出 staged 类型和完整消费式 Live Read 接口仍待实现；本地 Query 仍使用路径前后校验，没有同一文件描述符贯穿整个 Live Read。 |

本地 Parquet 的每次非空 `Read` 先通过公共 runtime 预占请求长度，完成后按实际返回字节结算；短读归还未用部分，失败读归还整次预占，取消也不阻止结算。读进行中，请求量暂时占用预算；全部 drain 后，公共计数与 subject 独立观察都保留实际 delivered bytes，core 不再事后重复收费。这一 reader 包装也覆盖依赖库发起的 Footer 和 Offset Index 读取。

本次静态快照中，从函数声明计至闭合括号，共享 Query 主编排从原约 1,182 行缩为 86 行，Parquet `run` 为 18 行，prepare 为 63 行、final validation 为 25 行；其他格式的原有运行分支仍为 895 行。这里的变化是 Parquet 的调用者能读到自己需要的操作边界，没有增加通用 Format trait、Service / Repository 层或新 crate。

最终 retained representation 的度量改用 `serde_json::to_writer` 写入计数 sink，移除了完整 arena 的临时 JSON 字节副本。这个度量仍然是当前 representation account；它不测量 allocator 峰值或 RSS，检查点也不能中断已经进入的系统调用。完整规范资源向量、跨格式扫描循环、并行性与原生验收仍需分别验证。

本轮验证：`cargo test --workspace --locked` 通过 742 个测试，8 个需要真实 Keychain、预备生成资源或外部 Silo 环境的测试保持忽略；`cargo fmt --all -- --check` 和 `cargo clippy --workspace --all-targets --locked -- -D warnings` 通过。工作区测试包含本地回环服务器，在允许绑定测试端口的环境中完成。新增回归包括 [`process_admission.rs`](../../crates/prisena-core/tests/process_admission.rs)、core 的读取预算控制，以及 Parquet 叶子的取消、可选索引错误和短读结算。本轮未进行原生 GUI 验收，也不延用历史 Browser Mock 或 native 结果。对应实施记录见 [ADR-0051 跟进](../decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#implementation-follow-up-on-2026-09-06)、[ADR-0052 跟进](../decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#implementation-follow-up-on-2026-09-06)、[ADR-0055 跟进](../decisions/0055-bind-one-path-to-each-native-window.md#implementation-follow-up-on-2026-09-06)。

## 2026-09-06 第二轮：提前预算与捕获热路径

独立的本地 Parquet Open 现在在开始时读取一次 process 剩余额度快照。Session 数量已满时，在读取目标源之前拒绝；其余情况将当时可用 retained bytes 作为额外上界冻结给 [`stage_standalone_parquet_session`](../../crates/prisena-core/src/parquet_open.rs)。快照不预留 slot 或字节，多个候选可以看见同一份剩额；最后发布仍须通过 [`ProcessSessionAdmission::admit`](../../crates/prisena-core/src/session_admission.rs) 的原子准入。另一个 Window 后来关闭 Session 不会放大已启动的 hint，因此当前 Open 可能保守拒绝，而新的 Open 可以使用释放后的容量。

这个入口覆盖 picker、Explorer、Open Latest，以及被显式作为新 Session 打开的本地 Parquet 表成员。整张表捕获时，不会给每个物理 child 各自重复发放一份完整 process 剩额；remote 与其他格式保持原有预算路径。permit 的 Drop 同时清理 count 与 bytes 并先释放锁，然后才在非 unwind 状态执行 debug assertion，避免清理过程把原有 panic 变成二次 panic abort。

捕获控制现在区分快速 `check_live` 和进度发布：前者检查取消与协作式 deadline，成功路径不锁公共账本或改写进度；后者按已完成的 Row Group 捕获单位报告。附加捕获 pass 增加同一 attempt 的总工作量，取消后释放 live guards 不会清空已完成单位与已经返回的字节。字节读取仍通过预占与结束结算控制，不能因减少进度通知而绕过读取预算。

第二轮开始前的 dev/debug、aarch64 基线每条路径预热 1 次并取 3 次样本：100 Row Group × 每组 1,000 Page 的 fixture 上，leaf Open + Close 中位数为 3,277.838 ms，core 为 4,070.073 ms。另一次不计时诊断观察到 2,500,617 次 checkpoint 和 2,200,006 对 read request/completion；两个路径的约 792.234 ms 差值还包含生命周期、调度、锁与准入等差异，不能全部归因于 hook。[测量方法、原始样本与边界](parquet-open-hot-path-measurement.md)

同机器、同 fixture 和参数的优化后记录显示，core Open 中位数从 4,067.082 ms 降至 3,357.397 ms（17.45%），Open + Close 从 4,070.073 ms 降至 3,360.255 ms（17.44%）；leaf Open 也下降 5.61%。独立诊断中的 checkpoint 降为 101 次，另有 300,611 次 cheap live check，2,200,006 对读请求/完成、实际读量与 retained account 保持一致。[原始记录与对照表](parquet-open-hot-path-measurement.md)

查询重复也已收拢：三种 remote table 的 settings 入口和三种测试 scope 入口分别共用实现，旧名字保留为 aliases；`other_targets::Target` 只容纳非 Parquet 的七种 Session 借用，dispatcher 显式构造，删除原先的运行时 Parquet 拒绝分支。

第二轮验证：`cargo test --workspace --locked` 通过 752 个测试，8 个需要专门环境的测试保持忽略；工作区 all-target Clippy（warnings denied）、rustfmt 和 diff 空白检查通过。真实 runtime 的中途 Page 扫描取消测试检查了任务、读句柄、预留与工作内存计数归零，同时保留完成单位和累计读量。上述 dev 实验不是 release、RSS 或统计显著性结论。纯 retained subject/source 拆分、同一描述符贯穿 local Live Reads、完整规范资源向量及原生验收仍未完成；当前改动不构成不可中断系统调用的时限保证。

## 2026-09-06 第三轮：共同准入与 Page Header 预读

Session 数量的提前检查已经移到共同 begin，八种本地格式和准备好的 remote Open 共用同一规则；Window busy 和已结束 request-id 的检查仍在其前。这个入口阻止满额时继续进行格式捕获，最终发布仍原子检查 count 与 bytes。Parquet 的 byte hint 由具体的 `LocalParquetOpenAttempt` 持有，独立本地 capture 的接口要求这个类型；generic `OpenAttempt` 不再包含可忘记处理的 `Option` hint。它解决这一条调用边界，不等于已经完成纯 subject/source 拆分。[当前生命周期与准入](../../crates/prisena-core/src/lib.rs)、[本地 Parquet 组装](../../crates/prisena-core/src/parquet_open.rs)

第三轮的本地 Page Header 读取增加了最多 64 字节的栈前缀，当时通过 `Cursor(prefix).chain(Take)` 与后续源字节交给同一个 Thrift decoder；尾部缓冲的后续变化见第四轮。短读按实际返回长度继续，长 header 从当前位置继续，不在初次解析失败后重新 seek 到 header 开头；prefix 与 continuation 的 `Interrupted` 读都会重试，计数只增加实际返回量。scanner 的边界是已验证的 Column Chunk end；Page Detail 的边界是 retained header 的精确结束位置，并检查其没有超出 retained file。[读取实现及边界回归](../../crates/prisena-parquet/src/inspection.rs)

这里必须分别看两种字节数：`headerBytes` 是 decoder 真正消费的 header 长度；source-read budget 则统计预读实际交付的全部字节，即使其中含有当前 Page 的 payload 或同一 Column Chunk 内的后续 header。减少 Read 调用可能增加总交付量，这部分不能从预算和测量里扣除。之前第二轮“读取总量不变”的结果只属于当时版本。

同机器、同 fixture 的正式 release 对照每条路径预热 1 次并取 3 次样本：core Open 中位数从 1,078.091 ms 降到 153.352 ms（时间减少 85.78%，前后时间比 7.03×），Open + Close 从 1,080.333 ms 降到 155.723 ms；leaf Open 从 978.981 ms 降到 145.933 ms。它使用自己的 release 基线，未与上一节 dev/debug 时间混算，也未采用 prefinal。[正式原始数据、编译器与二进制记录](parquet-open-hot-path-measurement.md#第三轮release-前后对照)

不计时诊断中的 Read 请求从 2,200,006 次降到 100,006 次（95.45%），真实交付量则从 3,281,037 增到 7,476,913 字节，多出的 4,195,876 字节全部计费。结构计数与 32,948,795 retained-account 字节保持一致。这是此 fixture 上“减少调用、增加交付量”的实际取舍；不能把同次 leaf/core 的差值都归因于 hook，也不能据此推断所有文件的性能或 RSS。

第三轮最终验证：`cargo test --workspace --locked` 为 **758 passed / 0 failed / 8 ignored**；`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo fmt --all -- --check` 与 `git diff --check` 通过。覆盖新增 Header 读取边界与 `Interrupted` 回归、按 fixture 实际 Row Group 数定位的 runtime 中途取消，以及八种本地格式满额提前拒绝和 remote Parquet 满额零 HTTP 请求。用户未要求在本轮完成纯 retained subject/source 或同描述符 local Live Reads，两项继续保留为后续工作；64-byte capture 预读不是数据快照、RSS 边界或原生产品验收。

## 2026-09-06 第四轮：宽 UTF8 统计与尾部缓冲

第三轮的短 header 改善不能直接推广到带较长统计值的 header。第四轮用显式 ArrowWriter 配置重现：固定宽度 UTF8、`EnabledStatistics::Page`、按场景开启 Page-header statistics，并将 `statistics_truncate_length` 设为 `None`。实验从源 Page 逐个检查统计是否存在、UTF8 min/max 的实际长度、header 长度及解码行值，没有只凭 writer 开关推断捕获内容。

新的 release 基线包含五个场景，100,000 个实际 header 的长度分别为 22、40、112、436、22 字节。对应 Page 扫描阶段平均 Read 请求原为 1、1、10、11、1 次；112 和 436 字节的统计 header 确实进入了第三轮未缓冲的 continuation。正式 before/after、每场景原始 JSONL 与完整对照已独立保存，五个 fixture 的哈希、源统计证据、结构计数和 retained bytes 均保持一致，不覆盖前三轮结果。[第四轮方法与完整结果](parquet-open-hot-path-measurement.md#第四轮显式-page-header-统计与尾部缓冲)

本轮将 continuation 改为 `BufReader::with_capacity(256, Take(...))`，仍由同一个 decoder 接着消费；`Take` 在 buffer 内侧，限制实际预读的 source end 与 header cap。64-byte prefix 和尾部预读的全部交付都计入读取预算，decoder 的 header 消费量仍是另一项证据。

正式 release 对照中，UTF8 40 字节带统计场景的 core Open 中位数从 578.050 ms 降到 224.156 ms（61.22%），Read/Page 从 10 降到 2，实际交付从 112 增到 319.842 B/Page；UTF8 200 字节带统计场景从 631.338 ms 降到 273.589 ms（56.67%），Read/Page 从 11 降到 3，交付从 436 增到 576 B/Page。新增交付全部收费，统计值没有被省略或截断。

短 header 并非全都没有回退：两个 INT32 控制场景的 core Open 分别变化 −0.72% 和 +0.25%；UTF8 40 字节、不带 header stats 的场景从 152.762 ms 增到 156.319 ms，增加 3.56 ms（2.33%），before/after 的三个样本范围没有重叠。这是本次实验中可见的小幅回退，虽然源 Read 仍为一次，也不能声称零开销；该实验没有将变化独立归因于 malloc。

预算回归使用真实 CaptureRuntime：先在实际长 header 上校准 prefix 后的首个 256-byte tail 请求，再令共同 metadata-source-read 额度恰好少 1 字节；拒绝保留原预算错误，没有被 Thrift 解码错误吞掉，并且资源 guard 完全释放。第四轮最终验证：`cargo test --workspace --locked` 为 **761 passed / 0 failed / 8 ignored**；workspace all-target Clippy（`-D warnings`）、rustfmt 与 diff 空白检查通过。前三轮通过数字保留为历史记录；纯 subject/source 拆分及同描述符 Live Reads 仍为后续工作。

## 2026-09-05 历史评审

- 日期：2026-09-05。
- 状态：解释与建议，非规范；没有修改正式架构决策或产品范围。
- 方法：静态阅读仓库源码、`CONTEXT.md` 和相关 ADR；未运行测试或性能测量，未把历史验收记录视为本次验证。
- 范围：本地 Parquet 的 Open、结构浏览、Preview / Page Detail、Query；其他格式仅用于观察现有接口的扩展压力。

## 先理解这里的“分层”

总体判断：责任拆分方向合理，值得保留。当前问题主要是 core 的组合实现过于集中、部分责任边界尚未由类型表达，以及一个实际的预算所有权范围差异；不能仅凭 crate 多就判断过度设计。

这里首先是按知识和生命周期划分 module，而不是请求必须依次穿过的固定层数。ADR-0039 的动机是让 Tauri 原生窗口逻辑与文件检查、Session 和执行引擎分开，让 Parquet 的知识集中在自己的实现里；它也明确说明，拆 crate 并不使完整应用依赖更轻。[ADR-0039：17–35、45–87](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0039-split-the-rust-kernel-by-concern.md#L17)

```text
React / Tauri IPC
       │
src-tauri                  原生窗口、文件选择、命令 adapter
       │
prisena-core               Session、Open、授权来源、操作编排与发布
       ├── prisena-parquet  Parquet 原生结构、格式校验、Preview / Page Detail
       ├── prisena-query    执行 DataFusion 计划、收集计划与结果证据
       └── prisena-capture Open 的进度、取消、工作许可与资源账本

prisena-model              各 module 使用的数据值与纯辅助函数
```

这是责任示意，不是完整 Cargo 依赖图。例如当前 Parquet 叶子没有依赖 `prisena-capture`，而由 core 从外面把同步 Parquet capture 包在 runtime 中；core 和 Parquet 都直接使用 DataFusion 的类型。[Parquet manifest：11–20](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/Cargo.toml#L11)、[core manifest：11–33](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/Cargo.toml#L11)、[core staging：8375–8426](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L8375)

| module | 用 Parquet 理解其责任 | 合理的边界 |
| --- | --- | --- |
| `src-tauri` | 用户选了哪个文件、命令属于哪个原生 Window | 取得路径并定位 Workbench，然后调用 core；不解析 Footer。[源码：559–590、938–949](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/src-tauri/src/lib.rs#L559) |
| `prisena-core` | 这次 Open 是否能成为 Session、请求属于哪个 Session | 组织 stage → publish，维护 Session 与 Account；为结构请求找到对应 Parquet subject。[源码：2457–2485、4587–4610](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L2457) |
| `prisena-parquet` | Row Group、Column Chunk、Page 是什么，如何取得可信证据 | 隐藏 Footer 表示，读取与保留 Parquet 原生结构，并给出有界投影。[源码：98–117、823–860](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L98) |
| `prisena-query` | 一次实际执行用了什么计划、产生多少行与批次 | 用同一个 physical plan 执行并收集终态指标，限制返回的结果证据。[源码：352–456](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-query/src/lib.rs#L352) |
| `prisena-capture` | Open 进行到哪里、是否取消、还能保留多少资源 | 管理公共生命周期与资源机制，避免 Tauri 或页面自行决定这些规则。[源码：1–40](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-capture/src/lib.rs#L1) |
| `prisena-model` | 分页边界、FileStamp、政策与证据值 | 数据和纯函数；不持有 Session registry 或调度器。[源码：1–95](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-model/src/lib.rs#L1) |

core 把少量调用转交给 Parquet，并不自动意味着“多余的一层”。它仍然负责 Session lookup 与操作的归属；如果移除这层，由 Tauri 或叶子实现这些规则，才会使 shell 或格式 module 同时知道不相关的生命周期。[结构命令：4587–4610](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L4587)

## 同一个 Parquet 文件存在两种读取生命周期

**Open 捕获结构。** Parquet 叶子取得并比较路径与实际打开对象的 witness，读取 Footer，保留有界 Offset Index 和所有已准入的 Page inventory。这里保留的是结构证据，没有把全文件所有数据行读入内存。core 随后检查预算并把 Session 与 Retained Account 一起插入 registry。[Parquet capture：880–981](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L880)、[publication：6840–6987](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L6840)

**浏览结构只做投影。** 点击 Row Group，`get_row_groups` 从 `current.structure.row_groups` 取分页切片；不再打开源文件。这意味着磁盘文件后来变化时，已保留的旧 Revision 结构仍然可以解释。[Parquet projection：823–839](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L823)、[结构快照定义：319–322](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/CONTEXT.md#L319)

**Preview、Page Detail 和 Query 是 Live Source Read。** 它们需要读取当前源字节，因此需要额外的 Revision 校验、操作资源限制和失败处理。Page 的结构列表与 Page Detail 不是同一份证据；已经取得的 Stored payload sample 也不代表完整文件的字节快照。[术语：359–366](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/CONTEXT.md#L359)、[Page Detail 入口：4645–4688](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L4645)、[变更拒绝：791–820](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L791)

本地 Query 的路径是 core 取得进程 Run 锁、校验 Parquet subject、向 DataFusion 注册固定的 `data` 表，再将通过只读 SQL 政策的 DataFrame 交给 query module。DataFusion 自己读取文件；SQL 不经过 Parquet 的结构投影接口。执行完成后 core 再检查来源是否变化，成功结果返回前端，由前端更新 Latest Run 并创建不可变 Run Tab；Rust Workbench 没有保存全部 Run 历史。[注册：5825–5841](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L5825)、[SQL 政策：6434–6443](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L6434)、[执行后检查：6588–6593](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L6588)、[前端 Run 所有权：2074–2086](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/src/workbench/workspaceReducer.ts#L2074)

这里的本地 Revision 由 canonical path、文件大小和修改时间派生；后续 `ensure_unchanged` 检查 size/mtime。它能检测通常的路径变化，但不提供内容快照或检查与读取之间的原子保证。已冻结的结构与以后读取的数据必须保留这一语义区别。[Revision：118–125](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-model/src/lib.rs#L118)、[Live 校验：790–814](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L790)

这一拆分是目前最有价值的设计。即使产品只支持 Parquet，也仍然面对正在被覆盖的文件、大 Footer、大量 Page 和多 Session；“完整准入后保留结构、数据按需读取”直接解释了哪些内容可信、哪些操作可能失败。其成本是 Open 必须提前扫描已支持的结构，文件越大越可能先等待或被预算拒绝；这需要测量真实使用体验，不能仅凭设计文字断定性能足够。[ADR-0050：25–46、72–100](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0050-publish-structure-snapshots-at-one-validated-boundary.md#L25)、[ADR-0052：156–190、443–463](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#L156)

## 哪些问题值得优先处理

### 1. “Process”预算实际由 Window 拥有

**事实：** `Workbench` 持有自己的 `sessions`、`session_accounts` 和 `session_admission_gate`。每次创建 Window Workbench 都初始化新的集合；`ProcessWorkbenchRuntime` 只共享 `run_gate`。发布时 Session 数量与 retained bytes 都从当前 Workbench 的集合计算。[所有权：257–298](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L257)、[初始化：389–407](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L389)、[准入：6907–6946](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L6907)

因此，当前代码能够限制一个 Window 内的 Session，但不能据此声称多个 Window 合计受到同一个 `policy.process` 上限约束。ADR-0052 却把默认 1 GiB 定义为 process retained envelope。这是责任归属与政策名称之间的真实差异，不只是文件组织偏好；旧 guide 中“没有 Session cap”的说法也不能照搬为当前事实。[ADR-0052：119–140、309–333](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#L119)

**建议：** 先明确预算究竟针对整个应用进程，还是每个 Window。若保持 ADR-0052 的 process 语义，在 process owner 放置合计准入账本与释放许可，Window 继续独立拥有自己的 Session；无需把各 Window 的 Session registry 合并。若选择每 Window 政策，则需要记录对既有决策的调整。验证应包含两个 Workbench 共享同一个 process runtime、分别接近预算时的组合准入与关闭释放。

### 2. Parquet 的“保留结构”和“读取来源”仍在同一个类型里

**事实：** `ParquetSubject` 同时持有 path、stamp、object witness、第三方 metadata、结构 arena 和可变的 live-read invalidation latch。结构投影目前确实没有 I/O，但函数拿到的参数类型仍然带有源路径与 Live Read 状态，因此“结构代码没有 source 能力”尚未成为完整的类型约束。[subject：105–117](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L105)、[live 状态：156–177](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L156)、[projection：823–860](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L823)

**建议：** 以 Parquet 为第一条链路，把不可变 `RetainedParquetStructure` 与 Session 的 source binding / live 状态拆开。结构分页仅接收保留结构；Preview 和 Page Detail 接收一次具体操作所需的 reader / authority。目标是让接口更难用错，而不是新增一组只负责转发的 Service、Repository 或 DTO 层。

这接近 ADR-0051 已接受的 staged / retained 方向。该 ADR 已明示：导出的 `Staged*` 类型、消费式 live-read lease 等仍有未完成部分；本报告不把示意接口当作当前实现，也不要求一次兑现整套未来设计。[ADR-0051：41–51、151–184](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#L41)

### 3. capture 机制存在，但 Parquet 内部尚未充分使用

**事实：** core 在一个 `run_blocking` 中完成 `load_parquet`，结束后才向公共 runtime 计入该 subject 的 metadata reads 和 retained bytes。叶子收到的是 Parquet policy，没有收到 runtime 的 checkpoint / reservation 能力。叶子有自己的格式限制，因此不能说“没有限制”；同样，也不能把这个调用外层的生命周期控制当作每个 Page 扫描步骤都可取消、或每次分配前都有公共预算许可。[core staging：8375–8426](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L8375)、[叶子限制：902–976](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-parquet/src/lib.rs#L902)

**建议：** 若大 Parquet 的 Open 延迟或取消体验成为当前产品问题，应把最小必要的 checkpoint 和资源预留接到实际扫描循环，再做有针对性的取消及预算验证。不要先扩成通用插件式 capture 框架。ADR-0051 已把 format-loop checkpoints 列为尚未完成的工作。[ADR-0051：41–51](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0051-freeze-format-native-structure-arenas-behind-a-capture-runtime.md#L41)

### 4. core 应继续组合，组合实现需要更集中于各自职责

**事实：** core 的 Query 编排函数目前从约 5654 行延伸到 6835 行，处理多种格式的 provider、访问 guard、执行与返回封装；`prisena-query` 接收 DataFusion 的 `SessionContext` 和 `DataFrame`。这说明现有 seam 是“Session 与来源编排 / 执行证据收集”，并非隔离 DataFusion 的通用引擎接口。[core Query：5654–6835](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-core/src/lib.rs#L5654)、[query interface：352–370](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-query/src/lib.rs#L352)

**建议：** 保留这条有实际责任的 seam。在 core 内部按 Session registry、Open publication、Parquet operation 和 Query orchestration 整理私有 module，让普通 Parquet 修改不需要理解所有格式分支；先缩小需要同时理解的代码范围，无需为拆文件再新增 crate。只有出现真实的第二执行引擎需求，才值得设计更抽象的引擎 adapter。

共享底座也要保持克制：capture 当前已经公开包含多个表格式的 resource vector / capture limits，model 则集中导出各格式预算。这些都是可见的扩展压力，不能单凭其存在断定错误；但今后增加一种格式时，应检查是否迫使只关心 Parquet 的调用者理解无关规则。[capture：21–49、120–166](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-capture/src/lib.rs#L21)、[model：30–49](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/crates/prisena-model/src/lib.rs#L30)

## 聚焦 Parquet 后的取舍

建议保持现有 shell / core / Parquet / query / capture 分工，以本地 Parquet 的三个路径作为验收主线：Open 后完整结构、Preview / Introspect 按需读取、SQL 的只读执行与真实计划证据。修正预算所有权，再逐步收紧结构与 source 的类型边界；后者属于接口深化，不需要产品先增加其他格式。

通用 `Format` trait、统一 Structure Node、运行时格式 registry、稳定通用 SDK、第二引擎 adapter，都没有成为这一轮 Parquet 工作的必要前提。既有 ADR 明确拒绝为了假设的未来消费者提前冻结此类抽象；保留格式原生接口，等真实扩展用例证明需要共享什么。[ADR-0039：68–71、89–96、128–145](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0039-split-the-rust-kernel-by-concern.md#L68)

其他格式和远程链路已经存在，收敛当前产品重点不等于自动删除它们或修改依赖策略。它们可以保留作结构对照与回归参考；是否减少发行入口、feature 或依赖图，应另作明确范围决定。[ADR-0039：82–87](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0039-split-the-rust-kernel-by-concern.md#L82)

本审阅只支持上述静态设计判断。Retained Account 不包括 DataFusion 执行内存、Preview / Detail 结果或整个进程 RSS；也没有用本次文档证明 native 生命周期、性能、资源上限或发布质量已经验收。[ADR-0052：283–306、458–463](https://github.com/prisena/prisena/blob/422f8d6da6ff4d30294f05db1d1bb2eb0a24364d/docs/decisions/0052-admit-structure-snapshots-through-a-versioned-budget-policy.md#L283)
