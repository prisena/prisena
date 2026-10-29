# 多存储浏览器：外部模型评审记录

日期：2026-10-29。用户明确要求通过 computer use 使用 Antigravity 的 Gemini 4 和 Claude 的 Opus 5.5，以最高可选思考设置独立 review，最后整合完整设计。

## 本轮输入与设置

- Gemini：Antigravity 新建独立 No Project 会话；模型菜单列出 Low / Medium / High，已选择 **Gemini 4 Argon High**。会话：`de9969bd-500b-48f2-93d1-baa3a9623201`，标题 `Multi Storage Browser Architecture Review And Implementation Strategy`。
- Claude：Claude 桌面 Code 新建独立会话；模型选择 **Opus 5.5**，Effort **Max**，同时打开菜单的 **Ultracode** 选项；最终控件显示 `Opus 5.5 Max · Ultracode`。会话采用 Plan，只读评审；会话：`local_9ec48035-7fee-47c4-80ff-508b7c921e51`，标题 `Prisena 通用存储浏览器设计审查`。
- ChatGPT：用户随后要求加入第三位 reviewer，并指定可用 Safari。通过 Safari 新标签页选择 Chat 模式；模型菜单显示 **Pro, 5 of 5**，Power 滑块在最高档。相同五份文件已上传并发送，聊天为 [架构审查 Prisena存储浏览器](https://chatgpt.com/c/6ae2dbc9-60f0-83ea-a654-4208cff2a00e)。未根据 UI 未显示的信息推断具体底层模型版本。
- 均要求不实施、不修改文件、不提交/推送、不访问其他项目，直接在聊天输出完整中文review。三者启动时均未主动提供其他模型意见；Gemini后续收到主评审独立代码事实勘误。
- 三者收到相同五份材料：Gemini/ChatGPT Pro通过附件，Claude通过指定绝对路径只读工具；UI已显示五个附件及Claude的五次文档读取。Antigravity附件数量上限为五，其他两份开源证据笔记通过已有文档的引用和评审包摘要提供，不宣称其独立附件已送达。
- 评审上下文固定到文档声明的原代码基线及 HDFS 约束；并行开发分支不自动变成本轮接受的事实。

以下 SHA-256 记录送审版本。整合时若修改这些文档，其新内容不冒称原输入。

| 文件 | UTF-8 字节 | 送审 SHA-256 |
| --- | ---: | --- |
| [storage-browser-review-packet-20261029.md](storage-browser-review-packet-20261029.md) | 20997 | `926effc8bda65619b53d1baef60a3a004e9bd4f232bfc8585fbe89e24bf4dc66` |
| [storage-browser-layered-architecture-20261029.md](storage-browser-layered-architecture-20261029.md) | 33651 | `dae2bb2ef6131024b1d61d0c9dfdddb516eb6e7e749d1d7bf3420a2132e12520` |
| [storage-browser-sftp-ssh-20261029.md](storage-browser-sftp-ssh-20261029.md) | 17080 | `0ac523b231b456307bf690af86786d07d04ab085bd9c0ee63f6eac448e9dd7d7` |
| [storage-browser-ftp-ftps-20261029.md](storage-browser-ftp-ftps-20261029.md) | 13377 | `6a05db63468507e24bcdfacf9767fd2668c88ca963a0835f18b8a7e782cbb069` |
| [storage-browser-design-20261029.md](storage-browser-design-20261029.md) | 31418 | `1c94b72fa0bb43ad11f116c1eff752e1cd0d5b0fb2e624740d3d4d4804e53c99` |

## 状态

**三位主模型的最终评审均已收齐，完整设计已整合。**

- [Gemini首轮与勘误](storage-browser-gemini-review-20261029.md)：首轮独立review完成；代码/ADR事实核对后，模型正式撤回两项过强P0判断并修正若干保证。
- [ChatGPT Pro评审](storage-browser-pro-review-20261029.md)：完整正文、八项裁决及验收建议已读取，页面显示`Response complete`。
- [Opus最终评审](storage-browser-opus-review-20261029.md)：主模型完成最终review。Ultracode额外流水线由主评审要求停止并收敛，保留4个已完成核验；6个未完成分支与后续验证未计为通过。模型/Max/Ultracode设置未降低。**不宣称整套子代理流水线已全部完成。**

最终入口：[完整设计与实施边界](storage-browser-complete-design-20261029.md)。其状态是本轮研究整合定稿，不是owner已接受的不可逆政策或native验收。

## 整合前的独立代码核对

以下为主评审团队对原仓库证据的静态核对，不是外部模型最终结论，也未运行 native 测试。

1. **逐 operation 不等于逐 RPC/page。** [ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md) 第3项以 reading Job / Host discovery-check Access Lease operation 为新授权单位，第7项明确规定同一非刷新 Generation 的后续 request/retry/cache gate。因此，有限、固定范围、明确 deadline/请求/字节预算的一次多页 operation 是可讨论的兼容解释；ADR 尚未指定每页为一个 operation，也未采用本提案的具体工作片额度。永久 observer 和反复周期校准不能合并成永续 operation。
2. **现有 Parquet 的简短 leaf Interface 并未移除 source guard。** [`RemoteRevision::options` 与 reader](../../plugins/formats/parquet/native/src/source.rs) 为每次远端 range 配置 If-Match/version，核对返回 metadata、range 和长度，并作 conditioned final HEAD；[`ParquetSubject::read_local_range`](../../crates/prisena-parquet/src/lib.rs) 在同一已打开 FD 上读取前后检查 witness。Query 成功前调用 reader 的 final guard。不能仅因 leaf 只有 len/read_range 就断言当前缺少逐次版本检查。
3. **上述保护有明确限度。** 本地 device/inode/size/mtime witness 不是内容 hash；远端条件读也依赖服务端遵守协议。HDFS/FTP/SFTP 的 source policy 必须分别证明，不能自动继承现有保证，也不能要求所有已接受源都改成不可变快照。

4. **S3 discovery的实际生命周期与HDFS不同。** 原Root保留一次AccessLease及签名材料；请求前gate存在，但生产Host列举未调用`admit_completion`，是需补的post-I/O fence。Connection edit不撤销旧Binding，且当前事件路径不等于Root已重绑定。未来自动同步的有限新授权及Root协调是明确行为变化，不能把它们写成现状。
5. **协议完成信号有实际反例。** 另行对官方固定commit源码核实Pure-FTPd226截断、ProFTPD/ OpenSSH跳项与OpenSSH错误映射；Apple命名文档支持大小写/normalization路径解析与精确条目拼写的区别。具体引用在Opus摘要和完整设计中；无需信任模型自报“已核实”。

## 八项开放问题的统一裁决

| 原问题 | 三方主要意见 | 最终选择 |
| --- | --- | --- |
| 有限内存/身份 | Gemini勘误偏有限前向窗口；Pro主张quota index；Opus偏HMAC槽位+有界选择扫描 | v1驻留/pin稳定，完整百万模式quota index；提前定义容量/anchor接口，不强制HMAC，不隐含全历史map |
| 大目录活性 | 均指出不可续列+固定期限可永远到不了尾部 | 有限Slice、进度受限状态、有限重启与低频重新资格化；不续期、不用过滤假装分区 |
| 删除/ABA | 均要求投影移除与物理删除分开；Pro补NameBinding，Opus补server跳项/名字解析 | 证据代次/区间条件提交；Qualified与ServerReported分开；正负迟到都防护 |
| 扫描/事件/投影水位 | 共同要求有限cut、持续提交、gap与背压 | 独立类型，ACK/reset有界；view reset不默认重启scan；无barrier不报全局caught-up |
| 共享 | 三者最终均可接受先不跨owner共享网络/认证 | 进程共享纯调度/预算；Root/owner投影和操作分开；后续共享独立证明 |
| 恢复 | 都要求信任/认证/网络/权限分开；对网络通知和权限重探策略有差异 | 类型化恢复；OS信号辅助；权限恢复检查是明文的有限政策，禁止探测时不承诺能自动察觉 |
| 来源保证 | 初轮Gemini过强后撤回；Pro/Opus要求source-specific | 保留实际Local/S3guards；按源/操作profile资格化；HDFS witness不代选，FTP/SFTP不机械套ETag |
| 结构复杂度 | 都支持保留双路径并减少公共抽象 | 私有module/enum、小型Browser Interface；保留真正权限/语义seam，feed/Catalog按实际接入实现 |

## 收尾验证

本轮仅编辑/新增存储浏览器研究文档。送审五文件SHA-256保持不变；本地链接和所有新文档空白检查通过。生产代码、生成wire、依赖、已接受ADR和正在进行的HDFS材料未由本任务修改。未执行性能benchmark、协议服务端fixture或native集成测试；最终设计列出的24项验证均为后续实施要求。

## 第二轮：HDFS 合入 main 后的复审（2026-10-29）

- **评审者**：用户要求同一 Claude 会话（Opus 5.5，Effort Max，只读）复审[完整设计](storage-browser-complete-design-20261029.md)，并结合 main 上已合入的 HDFS 工作一起考虑。
- **输入**：完整设计修订前的版本，UTF-8 47056 字节，SHA-256 `ec12b39c082433360e991cbbdef5cf67754feeeeb9ad88bc3c5d7ad81a44179c`。
- **文件位置**：本组 12 份文档原先只在 Codex worktree `codex/table-rows-integration-main`（停在 `d9c76985`）中，那里没有新的 HDFS 文档。现在已原样复制到主检出 main `a499f5eb` 的 `docs/research/`，复制件与原件的 SHA-256 逐份一致。
- **核对方式**：
  - 直接读取 ADR-0224、0226、0227、0228 和 HDFS Connections/Reader/remote reading/实现计划；
  - 读取仓库中 vendored 的 Hadoop `DFSUtilClient.java`（第 334–341 行，有符号字节比较器）；
  - 对比 `d9c76985..a499f5eb` 的 diff：浏览器相关代码没有变化，HDFS 应用接入尚未开始。
- **基线前进**：撰写期间主检出的 main 前进到 `eca77401`，已补充核对。HDFS 的协议化设置、路径编辑和 native keytab 输入已实现，发现与读取的应用路径仍未完成。H1 确认为已合入代码中的缺陷：`crates/prisena-hdfs-nn/src/listing.rs` 第 387 行用无符号字节序检查 NameNode 的有符号序输出。本轮没有修改该代码。
- **结论**：没有新的 P0。五处 HDFS 对齐（H1–H5）须在 HDFS 自动同步前解决，另有 H6–H10、N1–N6 的文档同步项。全文见[第二轮复审](storage-browser-opus-hdfs-alignment-review-20261029.md)。H/N 的分析未经独立审阅或对抗验证，也没有运行协议 fixture、native 或性能测试。
- **整合**：
  - 完整设计按复审内联修订，并新增第 19 节修订记录，验收场景增至 31 项；
  - 新增[并行执行计划](storage-browser-execution-plan-20261029.md)，把工作拆成波次、工作包与决策门 D1–D11；
  - 送审五文件以及另外五份文档保持字节不变；
  - HDFS 契约文档、生产代码、wire、依赖和 ADR 均未修改。
