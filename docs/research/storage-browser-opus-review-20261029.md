# Claude Opus 5.5 Max + Ultracode：最终评审与核查摘要

日期：2026-10-29。通过Claude桌面computer use完成，独立会话`local_9ec48035-7fee-47c4-80ff-508b7c921e51`，标题`Prisena 通用存储浏览器设计审查`。UI为**Opus 5.5 Max · Ultracode**，Plan只读。输入见[评审记录](storage-browser-review-record-20261029.md)。

本文为最终答复的结构化摘要，不是逐字transcript，也不记录思考过程。主模型已交付完整中文review、八项裁决、分期和验证用例。它明确区分核实事实、自身分析和未完成的交叉验证。

## 过程范围

Ultracode启动10个后台核查/审阅分支并安排后续验证。该流程持续较长，主评审随后要求停止本会话额外workflow，由主模型用既有材料和已得证据直接汇总，**没有降低模型或思考档位**。最终保留4份完成结果：代码基线、平台/协议、FTP/SFTP事实核对，以及P0质疑者；文档/前端事实分支、5个维度审阅及后续对抗/critic未完成，不计为通过。其他用户会话未被停止。

因此这是Opus主模型完成的设计review，不是“全部Ultracode子任务已通过”的声明。

## 总体判断与有效补充

Opus判断“需要关键修订后才能落地”；最终**未保留当前P0问题**，把潜在越权路径写成设计禁止项。保留Host观察/Worker读取、source-specific Revision与HDFS既定约束。

| 发现 | 独立核对与整合 |
| --- | --- |
| 服务端成功结束不保证列举无遗漏 | 主评审另查官方源码，确认Pure-FTPd上限后226且文本声明截断、ProFTPD跳过hidden/facts失败项、OpenSSH跳过lstat失败后EOF；加入CompletenessBasis，不能只凭226/EOF声明Qualified |
| OpenSSH NO_SUCH_FILE不等于确切叶条目缺失 | 官方源码同时映射ENOENT/ENOTDIR/EBADF/ELOOP；加入probe语义与目录绑定校验，不只按状态码删项 |
| APFS旧拼写可解析，不能证明原名称仍是当前目录拼写 | Apple命名规则支持该推论；保留实际枚举名、namespace facet和卷比较语义，不能用旧路径lstat永久保留幽灵项 |
| 扫描positive也可能覆盖较新的negative造成复活 | 加入正负证据观察区间与native代次；有重叠/无可证明先后时重探，不按回复到达先后排序 |
| S3浏览client持有Root生命周期lease，不是每轮重新取得 | 主评审代码核实；目标有限操作fresh lease是明确行为变化，须在实施前确定政策，不能用HDFS ADR描述S3现状 |
| 生产Host列举缺admit_completion，撤销后到达页可能被插入 | 主评审代码搜索核实存在此缺口；未作race复现。列为自动同步前置修复，与现有Worker range/final guards分开 |
| Connection edit发布新revision但不撤销旧Binding | 主评审核实；最终设计单列registry→Root重绑定，不迁移已打开Session，不把edit等同revoke |
| 列举Root与识别Root可能绑定不同对象，慢I/O存在嵌套锁影响 | 采用共同Root/Directory绑定、锁外I/O和固定锁序；具体UI阻塞和TOCTOU仍须native复现与验收 |
| 清理派发不能被访问撤销一并阻断 | 清理仅限原资源的有限关闭权能，不取新凭证/用户数据，不扩大endpoint；未清理仍计费 |
| HDFS列举请求locations会带来额外块级数据/成本 | 采用最小Host metadata调用面和不请求locations原则；精确RPC/client清单由HDFS独立gate冻结，不把review变成新来源授权 |
| UI默认页不等于Host省略参数时的默认值 | 另核对`src/api/index.ts`、`evidenceWindow.ts`与contract：UI缺省50，Host fallback100，最大500；最终设计已分清 |

## 不直接采用的建议

- 不强制采用确定性HMAC展示ID：驻留范围内随机opaque ID即可，不需要新密码学依赖；如果以后采用hash，它仍不提供全历史seen集合，也不能把可后补kind放进稳定key。
- 不把S3 PerKeyStrong或HDFS单批锁自动提升为任意区间、跨页无遗漏或全局快照；更强覆盖需要精确profile/范围证明。
- 不对所有来源宣称回收窗口可用一次请求重定位，seek/token能力须单独验证。无序选择扫描可作为受限重定位策略，但不是完整百万目录低成本任意回看的承诺。
- 不永久删除未来changefeed接点；v1只实现本地提示和自动校准，HDFS inotify不作为默认能力。未来有合格来源时仍可独立采用。
- 不采用未经本轮独立确认的具体比较器、OS最低版本、系统调用可用性或TLS库兼容性作为已实现事实；这些属于接入前验证。
- FTP认证的TLS要求是合理的未来安全profile建议，但本次不批准明文匿名来源、新凭证方法或降级策略；采用时按既有决策流程明确。

## 八项裁决与主评审选择

1. **身份/窗口**：Opus偏向确定性名字槽位、有界pin和key窗口，无seek时全扫选有限K。主评审选择v1驻留稳定+可选明确重定位；完整百万体验采用提前定义的quota index目标。两者都不能声称无状态任意回看。
2. **活性**：支持有限连续扫描、估计成本、无法推进时明确Unreachable/ProgressLimited；估计不是安全或完成证明，实际预算仍硬执行。客户端过滤不冒充服务端分区。
3. **删除/ABA**：采纳附证据的投影撤下、ServerReported视图与确切名字probe分离；不采纳未经qualification的区间删项捷径。
4. **水位**：采纳有限cut、提交与caught-up分离、gap与重建；FSEvents flush只能按其实际范围使用，不能称内核全局barrier。
5. **共享**：v1只共享预算/调度/代码和受控本地提示，不跨owner共享网络操作或认证。每个owner自行复核范围。
6. **恢复**：保留端点健康、凭证/信任与协议错误的分类；网络通知是辅助；权限恢复检查需要明确预算/政策。
7. **来源保证**：采纳多轴source profile、Host政策裁决/Worker执行。各源具体充分保证不由本review决定。
8. **复杂度**：采纳私有enum/module和一个深Browser；已有Source Admission继续复用。不要求公共六层trait、新动态registry或万能read接口。

## 核查来源

- [Pure-FTPd MLSD](https://github.com/jedisct1/pure-ftpd/blob/3097dd7841dd65952bf37c474f182e342760e2d2/src/ls.c#L1062)：达到上限后的成功码与截断提示；不是“完全静默”。
- [ProFTPD MLSD](https://github.com/proftpd/proftpd/blob/1aa0134dc2b69bb6ee6479ce5734591606bd9894/modules/mod_facts.c#L1744)：hidden/权限/facts失败与最终回复。
- [OpenSSH READDIR](https://github.com/openssh/openssh-portable/blob/e4d03fbf9227cce08844c2fa9b51ffffb3985849/sftp-server.c#L1121)、[状态映射](https://github.com/openssh/openssh-portable/blob/e4d03fbf9227cce08844c2fa9b51ffffb3985849/sftp-server.c#L213)。
- [Apple APFS FAQ](https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/APFS_Guide/FAQ/FAQ.html)。
- 仓库的[`remote_roots.rs`](../../src-tauri/src/remote_roots.rs)、[`remote_discovery.rs`](../../crates/prisena-core/src/remote_discovery.rs)、[`connection_registry.rs`](../../crates/prisena-core/src/connection_registry.rs)、[`workspace_root.rs`](../../crates/prisena-core/src/workspace_root.rs)及[ADR-0213](../decisions/0213-own-hdfs-keytabs-and-delegate-job-tokens.md)。

这些核对不替代候选库采用、真实服务端cohort、native应用和性能验收；完整整合以[最终设计](storage-browser-complete-design-20261029.md)为准。
