# Gemini 4 Argon High：评审结论与勘误摘要

日期：2026-10-29。通过 Antigravity computer use 完成；会话 `de9969bd-500b-48f2-93d1-baa3a9623201`，标题 `Multi Storage Browser Architecture Review And Implementation Strategy`。模型菜单已确认最高可选档为 High。输入与哈希见[评审记录](storage-browser-review-record-20261029.md)。

本文是主评审对两次**最终回复**的结构化摘要，不是逐字 transcript，不记录模型思考过程。首轮为独立设计 review；第二轮提供主评审的代码/ADR核对事实，要求订正过强结论。两次均未授权代码修改。

## 有效发现

1. 分层和浏览/读取双路径方向正确，但有界内存下的身份、去重、回看和删除需要具体算法，不能只声明“稳定ID且无O(N)状态”。
2. FTP MLSD 与 SFTP handle 不能依赖用户无限暂停后继续；必须有有限操作、idle期限、协议清理和明确Partial，避免不断重连重扫却永远到不了尾部。
3. 长期观察与有限授权操作要分开。协议会话不能因持续UI兴趣变成永续凭证。
4. 持续事件下不能每次废弃整轮扫描；冻结dirty批次、分开来源/应用/投影水位，允许发布仍在追赶的观察。
5. 取消控制柄应能独立于阻塞中的driver发出；需要真实task/handle/parser清理及预算结算。Rust伪代码的借用形状提示需要说明控制所有权，不能单凭签名声称已发生运行时死锁。
6. marker探测必须按兴趣和预算触发，避免每个远端子目录都追加探测；FTP550不证明不存在。
7. 不必把职责层次全部实现为public trait或独立crate。保留浏览/源读取、授权/缓存、格式/Catalog/存储三组实际区分。

## 首轮过强判断与第二轮正式更正

| 首轮判断 | Gemini 勘误 | 主评审裁决 |
| --- | --- | --- |
| 多页ListSession必然违反ADR-0213，属于P0 | 撤回必然违规，改为P1 operation粒度未定义；有限多页operation可以持有同一非刷新Generation并逐次gate | 采纳勘误；以有限OperationSlice定义，不强制每RPC登录 |
| Parquet leaf仅len/read_range，因此现有P0缺逐次版本guard | 撤回；承认现有If-Match/version、返回witness/range/length、本地同FD前后fstat及Query final guard | 保留现有leaf seam；新增Adapter另证source契约 |
| HDFS BlockVectorPinned充分，S3条件读可称ConditionalImmutableObject | 撤回充分性与通用不可变表述 | HDFS witness继续独立gate；source profile不作万能强弱排序 |
| S3/HDFS有序页即可作区间删项/任意start_after回看 | 撤回有序推导快照、反向页和通用seek | 能力逐轴声明；缺失只是投影候选 |
| 两轮FTP MLSD未见可确认删除 | 撤回物理删除含义；FTP550始终未知 | 移出投影与源不存在分开，迟到结果带条目观察代次 |
| Vault绑定加密磁盘索引与安全擦除 | 删除该建议 | v1不采用；未来有界索引是独立产品/隐私/依赖选择，不绑定现有credential vault |
| 1.5秒close/drain即可保证资源归零 | 更正：数值待测，SocketRetire不等于join/Drop/account-zero | 采用Stopping/Draining/Quarantined结算，未释放继续计费 |
| Local目录路径竞态直接归P0 | 降为Local Adapter需要加固的P1设计项 | 源码基线已披露浏览path-based限制；需要descriptor-relative改造和native竞态验证，不能把研究当复现 |

## 勘误后的保守算法建议

- 采用有上限的前向窗口加固定集合；展示ID只在驻留生命周期内稳定，不持有全部历史身份。
- 最小实现达到窗口上限即明确截断；若后续允许滑动回收，离开已驻留区的回看可能重启到首段，不能伪造后端反向分页。
- 一个有限ListSession内连续分批读取；到EOF或预算/deadline/idle界限后按协议清理。正常结束以外一律Partial/Truncated。
- 对已知无法在当前限制内完成的大目录，抑制无效高频全扫；仍可维护保留窗口，公开未覆盖范围。不能承诺所有尾部新增自动发现。

主评审采纳这些约束，但不将“第一阶段不做磁盘索引”升级为永久排除索引，也不接受因没有瞬时网络恢复事件就断言自动轮询不满足无需手动刷新；恢复信号是延迟优化，真实恢复仍依赖请求结果。

## 范围

Gemini 的总体判断为“需关键修订后可落地”。这不是代码漏洞确认、实现验收或性能实测。最终采用内容由[完整设计](storage-browser-complete-design-20261029.md)及三方裁决记录决定。
