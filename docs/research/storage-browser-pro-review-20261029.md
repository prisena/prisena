# ChatGPT Pro：独立架构评审摘要

日期：2026-10-29。按用户追加请求，通过 Safari 将与 Gemini/Claude 相同的五份文件送入独立 Chat；UI模型菜单为 **Pro, 5 of 5**、Power最高档。聊天：[架构审查 Prisena存储浏览器](https://chatgpt.com/c/6ae2dbc9-60f0-83ea-a654-4208cff2a00e)。输入版本见[评审记录](storage-browser-review-record-20261029.md)。

已在页面看到完整结论和`Response complete`。本文为最终答复的结构化摘要，不记录思考内容，不是逐字转录。Pro声明按附件和协议原文审查，未把所给代码/ADR摘要冒称完整仓库复验；主评审另外保留其静态代码核对。

## 总体判断

需关键修订，分层方向可以保留。原设计已明确浏览/读取、指纹/Revision、逐操作授权、部分覆盖不等于删除和真实drain，不能重复把这些原则判为遗漏。主要缺口是原则如何在有限状态、乱序响应和资源不足时仍成立。

## 主要意见与整合裁决

| Pro意见 | 主评审处理 |
| --- | --- |
| P0-A：operation范围和完成检查未封闭，可能永续授权；反向错误是expiry/lock误杀合法在途完成 | 采用有限OperationSlice与独立DispatchTicket/Completion规则；不将未来错误实现路径当成当前已复现漏洞 |
| P0-B：只检查Mount epoch不能阻止子目录同名替换，AdmittedScope需真实范围证据 | 增加DirectoryBindingEpoch、ScopeEnforcement资格、名字当前位置/先前同对象的选择区别；当前Local浏览加固仍须真实验收 |
| P1-A：Host页回收而WebView累积仍无界；精确全扫描去重和回看需要状态 | 两端有限窗口；大目录目标采用有配额外部索引；纯内存v1如实限定身份/回看，不假装完整百万体验 |
| P1-B：不可续列+固定deadline可产生确定性尾部饥饿 | 明确ProgressLimited、有限重启预算和恢复触发；索引也不创造后端续传 |
| P1-C：probe对象/名字混用及晚到否定结果导致ABA误删 | NameBinding与OpenedObject分开；probe带观察代次/目录绑定/区间；条件提交；撤下投影不等于物理删除 |
| P1-D：等待dirty清空造成活锁，EOF可能早于之前的SFTP回复 | 有限cut与分批提交；EnumerationEndEvidence验证协议终止、所有在途回复及无截断；无可靠barrier不声称caught-up |
| P1-E：epoch/sequence只检测缺口，不解决IPC保留量 | 增加ACK/credit等价语义、有限在途、锁存reset、Status序号、view reset不自动重启合法scan |
| P1-F：drain超时仍有实际工作；cleanup等待数据permit会死锁 | 独立控制柄/supervisor，预留清理额度，Quarantined仍计费且限制新工作；close不等于join/account-zero |
| P1-G：暂停状态无出口；临时KDC失败不该永久等用户 | 类型化恢复计划；信任/凭证事件与暂时基础设施失败分开；权限恢复检查是明确独立政策，不是隐藏无限retry |
| P2-A：kind Unknown→File、缺native ID→取得ID被当成新身份 | key只含原始名字位置和稳定namespace facet；可后补属性作为证据，不制造伪替换 |
| P2-B：UI页、native批次、网络请求混用 | 分别计数；现有S3500条是具体实现事实，不是通用倍数定律 |

## 八项问题的推荐方向

1. **有限内存/稳定身份**：完整百万无序目录采用quota index+内存/前端window；身份稳定限定索引代次和保留范围。纯内存重扫是能力较小的备选，不能永久记住全部历史。
2. **活性**：分别报告当前operation可继续、跨operation可续、实际额度能否到尾；只在真实服务端支持时分区/续列。
3. **删除/ABA**：采用条件提交的投影withdrawal，不能从两轮未见或某次probe推断未来永久不存在。
4. **水位**：scan、source feed、UI projection各自类型，有限cut和gap。只有验证了snapshot/feed bootstrap才可额外声明某source cut。
5. **共享**：v1仅共享纯调度、预算、不可变非秘密配置和代码；网络、认证连接、cursor和reader按操作/owner隔离。
6. **恢复**：scheduler执行Adapter的类型化恢复动作；OS网络通知是延迟优化，不是正确性前提。禁止探测且无通知时，不可能自动知道ACL恢复。
7. **source guarantee**：保持来源专属profile；Host政策裁决可用组合，Worker执行；插件不能通过自报较弱需求绕过既有政策。
8. **结构**：一个深StorageBrowser、少量私有端口与静态registry；不新增万能client或六层public trait；Catalog先保留真实接点。

## 分期与重要取舍

Pro建议在阶段A就冻结窗口/索引容量模式、定位语义、结束证据、dispatch/completion及ACK/reset，再交付Local/S3自动更新；HDFS双接点并行，不等待FTP/SFTP选库。后续来源逐项验收范围、清理和读取资格。

与Gemini勘误后的保守v1相比，Pro更强调**完整百万体验需要外部索引**。最终方案采用明确的两种profile：v1先交付有限窗口；完整大目录模式以有配额索引为目标并提前定义接口。未采用隐含持久缓存、自动扩容或Vault绑定方案；索引的依赖与隐私政策仍须独立实施决策。

两个优先原型分别验证：目录窗口/索引、授权fence和IPC状态机；真实SFTP/FTPS的流式枚举、结束证据、取消与清理。设计、协议库、native应用和性能是四类独立证据，本次均不冒称已经通过。
