# UI 巡检阶段 3：回调警告与 Worker 丢失后的捕获缺口

日期：2026-10-07。实现基线：`ad66f197`（[PR #611](https://github.com/prisena/prisena/pull/611)）。
原始巡检源：`847ea2e3`，见[巡检报告](ui-observability-audit-20261007.md)；本阶段证据留在主仓库的
忽略目录 `target/ui-audit-evidence/phase-3/`，不随 worktree 删除。

后续状态（2026-10-07）：解锁后的[原生验收](ui-audit-native-acceptance-20261007.md)确认 capture 代际修复；
N01 原始监听已定位，随后的冷启动对照和 production-adapter 回归确认 Owner/Editor callback realm 错位，
见下文 N01 follow-up。以下“归属未确定 / native GUI pending”保留的是阶段 3 实施时的证据边界。

结论：Worker 丢失后的持续缺口已有可重复的根因和修复。Tauri 回调警告已复现两条候选路径，
但审计回调的归属仍未确定；本阶段不改动回调清理逻辑，也不抑制警告。
**native GUI pending**：桌面检查为 `locked=1 onConsole=1`。下述真实 Worker 测试使用正式
supervisor、posix_spawn、Seatbelt、gRPC 和独立诊断 FD；没有 WebView、原生菜单或 Web Inspector。

## A：`[TAURI] Couldn't find callback id …`

### 已有证据及其边界

- `native-console-check.json` 保留 warning counter 34，Errors 筛选为空。
  `183-native-console-warnings.ax.txt` 可见 33 条：1444171856×4、2230915060×8、2587499542×5、
  3049912527×8、3297233598×8。计数器比 AX 可见行多一条，不能将可见行声称为完整 Console 导出。
- AX 仅记录 Console 在 11:13:11 AM 打开；每条 warning 没有出现时间、注册来源、事件名或窗口身份。
  `audit-index.json` 与 S34–S40 的 manifest 能给出捕获顺序，不能把这五个随机 callback id 对应到
  Worker 丢失、Editor Window 关闭、捕获切换或某个 Job。因此两类异常的关联没有成立。
- `bun.lock` 固定 `@tauri-apps/api` 2.11.1；`Cargo.lock` 固定 Tauri 2.11.5。
  这两个版本的对应协议已读取，不以主版本号相同推断正确，也不据小版本号不同推断错误。

### 已执行的定向实验

`tauri-event-lifecycle.mjs` 使用已安装的 API 和锁定 Rust 包生成的原始 JavaScript 模板，
仅以受控 IPC 调度替代原生 transport。从主仓库执行（也可将第二个参数替换为已安装锁定依赖的 worktree）：

```bash
bun target/ui-audit-evidence/phase-3/tauri-event-lifecycle.mjs \
  "$PWD" \
  "$HOME/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tauri-2.11.5"
```

这是协议实验，不是 Browser Mock 或原生验收；日志保留实际警告，没有修改 Tauri 的 warning 输出。

1. API `_unlisten` 先在 JavaScript 中注销 callback，再等待 Rust `plugin:event|unlisten`。
   Tauri 的本地注销模板保留事件表中的 handler id。暂停 Rust unlisten，向该 id 交付八个已排队事件，
   稳定产生同一 id 的八条 warning；Rust 接受 unlisten 后，新的事件目标列表不再包含它。
2. 拒绝 Rust unlisten 后再发六次事件，产生同一 id 的六条 warning。
   Prisena 的若干清理包装会吞掉 unlisten rejection，所以该路径仍需原生测量；受控拒绝不是审计中
   发生拒绝的证据。两份 capability 都包含 `core:default`，不支持直接归因于缺少 unlisten 权限。
3. Channel 的乱序消息与 end 顺序实验正常：数据按 index 排列，end 等待之前的数据，最后注销一次。
   Rust `Channel::clone` 共享同一个 `Arc<ChannelInner>`，只在最后一个持有者退出时发送 end。

精确版本的源依据：
[Tauri 2.11.5 Channel](https://docs.rs/tauri/2.11.5/src/tauri/ipc/channel.rs.html)、
[Tauri 2.11.5 event scripts](https://docs.rs/tauri/2.11.5/src/tauri/event/mod.rs.html)、
[API 2.11.1 event](https://github.com/tauri-apps/tauri/blob/%40tauri-apps/api-v2.11.1/packages/api/src/event.ts)、
[API 2.11.1 Channel](https://github.com/tauri-apps/tauri/blob/%40tauri-apps/api-v2.11.1/packages/api/src/core.ts)。

### 排除项与仍未确定的项

`runFormatJob` 没有手动注销 Channel callback；终态只是让应用层忽略后续消息。
`JobEventHub` 在同一锁保护下移走终态 watch，非终态发送使用同一个 Rust Channel 的 clone。
因此“每次 clone/drop 都提前发送 end”与“前端终态手动注销、Rust 却继续发送”不符合当前代码。
这不是完整的原生 Job Channel 排除：WebView reload、重复反序列化或错误 realm 仍需在实际 warning 上定位。

事件清理竞态和静默 unlisten 失败均可以产生审计所见的重复形状；一次 reload 后保留原生监听器也可能
产生该形状。现有证据不能在它们之间裁决，不能因为一个候选实验复现 warning 就修改 Editor 或捕获监听器。
Native hover 是串行 invoke，没有长期 Channel/listen；一般 invoke 的回复也没有证明能重复使用这些 id。

### 解锁后所需的精确原生实验

在独立 identifier/productName 的 debug bundle 中，记录 Host/Worker hash 与源码提交，ad hoc 签名后
`open -n`，运行 `caffeinate -d -i`。Web Inspector 从冷启动开始保持 Console；每段结束保存完整 Console
与 AX，不仅截图可见行。依次隔离：Open/成功 Query/失败 Query/取消 → Editor 打开、返回、关闭、重连 →
Record/Stop/Save、Watch/Save → Worker SIGKILL/Retry/Open → 两次后续 Record/Stop。

对第一个实际 warning 的 id，用 Web Inspector debugger 在 Tauri `registerCallback`、
`unregisterCallback` 与 `runCallback` 设断点，保存注册/注销/迟到交付的调用栈和窗口 realm；
同时在 event `_unlisten` 观察 event id、事件名及原生 Promise 结果，在 Channel end 观察 index。
只有这样才能分辨排队事件、未完成/被拒绝的取消监听、Channel end 或 reload 后的持有者。
诊断记录只保留回调/事件归属与时间，不采集 SQL、源路径、Job 数据或完整业务 payload。

### N01 后续根因与修复（2026-10-07）

原生初次验收的第一个缺失 id 属于 `format-capability-directory-changed`，随后还有 Settings 事件；
它们早于 Query Cancel、Editor 显式打开、capture 和 Worker loss。基线 `ae74b4a6` 冷启动
只执行一次 Open demo：Console warning counter 从 0 到 2；System → Dark 后累计 5。
冷启动事件表有两份目录监听、六份 Settings 监听；其中预热 Editor 的目录 handler
**1769189937**、Settings handler **3672820286 / 3727749332 / 527671649** 不在 Owner callback Map。
第一条缺失交付命中 1769189937，`runCallback@user-script:5:282:5` 的栈指向 Owner 的 native event 脚本；
同一事件的 Owner handler 572214473 存在。基线 log 没有这两类事件在 Open 后的 register/unregister，
原始 id 的 child 注册发生在断点安装前，不能伪称捕获了其完整注册栈。

**订阅 churn 假设被排除**：使用真实 bootstrap/store、ThemeProvider、evidence/default followers 和 SettingsWindow，
仅替换最终 native listen/read ports。在模拟 Open 的目录 revision 2–4、settings 广播、refresh 与 React
更新前后，每个 realm 始终是目录 listen/unlisten **1/0**、Settings **3/0**。打开 Settings 才变为
**4/0**，再更新仍 4/0，关闭为 4/1；realm teardown 为目录 1/1、Settings 4/4。
这些是消费者生命周期单测，真实 Open 由上述 native 对照补充。

**确认的 owning seam** 是 ADR-0120 已明确的同源 popup IPC 路由：Editor 的 `transformCallback`
将 id 注册在 child JavaScript Map，但继承的 IPC 在 Host 中到达 Owner。原先两个 adapter 直接调用 child
Tauri `listen`，Host 把 handler id 和 event script 放在 Owner；因此 Owner 收到不存在的 id，
并且预热窗口即可出现，不要求用户先打开 Editor。不是一次注销之后的迟到交付。
`application-event-native-adapters.test.ts` 在真实 API adapter 上令 child callback 注册失败，旧实现稳定 red
（`transport-red.log`），修复后的两个 adapter 只使用 parent transport、child callback 数为零；
`application-event-transport.test.ts` 用真实 Tauri JS API 和 Owner host 验证注册位置、精确 child 授权、
关闭后不交付、五订阅上限，以及安装晚于关闭时恰好一次 unlisten。

修复只让这两个 closed-name application events 通过现有 Owner/child 接缝注册与转发。
Bootstrap 早于 projection connect，因此以 retained entry 的 exact Window 验证身份，不要求 projection 已连接；
window-lifetime subscriptions 不随 projection reconnect 重建。Child 保留原有 generated 解码和 store。
关闭或 dispose 立即停止转发；install Promise 晚到也只 unlisten 一次，新增清理错误不吞掉。
上限为每个 Editor 五个（三个 Settings follower、目录 store、可选 Settings view），不增加权限或 wire。

隔离 fix bundle `ed0ab174` 的相同 Open / System → Dark flow 为 **0 → 0 → 0**；
冷启动六个 Settings / 两个目录 handler 都存在于 Owner。COUNT、Editor 打开、Owner Light 同步、
返回并关闭后 Console 仍为零。[N01 native follow-up](ui-audit-native-acceptance-20261007.md#n01-后续根因与原生复核2026-10-07)
保留签名后的 Host/Worker hash、对应截图与限制。证据在主仓库
`target/ui-audit-evidence/native-followup-20261007/{n01-main,n01-fix}/`。
本结论只覆盖这两个已实测的拥有者，不宣称所有潜在 Tauri cleanup race 均不存在，也不抑制 warning。

## B：Worker 丢失后每份捕获持续 `closedRealms=1 / missingFinal=2`

### 根因与差分证据

原始 S30/S31/S32/S33 为 0/0；S34 Worker 丢失后，S34–S39 同一 Host 均为 1/2；
新 Host 的 S40 为 0/0，全部 `invalid=0`。`workerTailUnavailable=1` 在故障前和 S40 也出现，
不是本次持续缺口的专属标记，不能拿它证明 Worker 丢失或诊断端点身份。

三个可分别验证的生命周期缺陷形成该路径：

1. `ConnectionInner::diagnostics` 保留端点 `Arc`；连接的 lane retirement 没有将诊断参与标为 unavailable。
   真实 SIGKILL 后，supervisor 已发布 Failed、业务连接已失效，但端点仍为 open。新增的真实 Worker
   断言在旧实现上失败（`lost-connection-red.log`）。持有 Session/Run 的旧连接因此能延长诊断端点存活。
2. 注册表 Begin 仅以 `Weak::strong_count` 排除已释放对象，并每代重置 `closure_reported`。
   保留的已关闭端点被反复纳入，新代再次发 closed marker。注册表回归在旧实现失败于“下一代必须排除
   已退出端点”（`retained-endpoint-red.log`），修复后失去端点的代际报告一次，后续两代不再报告。
3. 已退出 receiver 的 `set_generation` 仍递增 revision 并等一秒 Condvar acknowledgement。
   退出线程已无法确认新 revision，旧 Off 在 Host 发布状态/flush 前耗尽 WebView 的一秒 final 窗口。
   receiver 回归在旧实现耗时约两秒（Off + Begin）而失败（`retired-receiver-red.log`）。

差分实验保留连接 retirement 的修复，仅恢复基线的注册表和 receiver 实现；同一个真实 Worker 捕获
测试在 Off 后的 Host tick 提前冻结，输出恰为 `closedRealms=1 / missingFinal=2 / invalid=0`，
随后失败于“应仍为 Stopping”（`capture-starvation-red.log`）。恢复修复后，同样顺序及时发出 flush，
两个模拟 WebView final 均被正式 recorder ingress 接纳：故障捕获为 1/0，之后两代为 0/0。
第三代包含新 Worker 的 Open/COUNT，旧 Session/连接仍保留且仍为 Lost。

这些测试证明 Host、registry、receiver 的缺陷和修复；final 输入在 headless 测试中模拟。
原生 WKWebView/菜单实际交付是否完整，仍须解锁复核，不能用上述结果替代。

### 修复边界与不变项

- 业务连接退出以已有的 atomics-only `unavailable()` 关闭诊断参与，不等待诊断 socket disposal。
- 新 Begin 仅纳入 open 端点；Off 先保留并排空旧代未报告的 closure/已排队证据，不提前丢掉损失标记。
- 已关闭 receiver 立即拒绝 generation 变更；等待中的关闭也终止 acknowledgement 等待。
- Standards 复核发现，Off 时仅做原子 unavailable 会让 receiver 继续停在 `poll(-1)`，新 Begin
  过滤旧端点后也没有机会唤醒它。诊断 consumer 现在先关闭 socket、唤醒 receiver 再排除它；
  业务线程仍只做原子标记。保留 `Arc` 的 Off → unavailable → consumer Begin 回归在旧拒绝路径
  上失败于 socket 未释放（`parked-receiver-red.log`），修复后检查 socket 释放与线程退出。
- recorder 不清除或重写已冻结的覆盖计数。单测刻意不交付两个 final，故障捕获仍为 1/2；
  正常交付 final 的下一代才为 0/0。没有将缺尾部样本重新标成完整。
- 独立诊断故障仍不 fence 业务连接、不改变 Job 结果；bounds、wire、数据无关性、权限与本地导出不变。

### 原生复核仍需执行

以同一 Host 完成一份正常捕获 → 捕获中杀掉真实 Worker → Stop/导出 → 保留 Lost Session/Run，
再做一次无新 Worker 的捕获 → Retry/Open/COUNT → 再做两次捕获。记录每份 canonical manifest、
Clock realms、Worker 进程身份和 Console。故障捕获应保留真实缺口；后续捕获不得继承旧端点的 closure，
final 缺失只按当次实际交付计数。检查两个 Owner/Editor 的最终段均可在截止前抵达。

## 验证与证据

最终自动化结果、命令及 native 状态见[台账阶段 3 验证](ui-audit-improvement-plan-20261007.md#阶段-3-验证2026-10-07)。
`phase-3/` 留有原始 manifest 摘录、五个 red 日志、green 日志、Tauri 协议实验和源码绑定。
本阶段没有 UI、前端或 wire 改动，也没有 Browser Mock 验收。
