# Storage Browser 与 HDFS 接续验证（2026-11-02）

**状态：源码已按工作包发布；首轮证据与发布复评分别记录。正向凭证和完整原生验收仍待完成。**
基线是 main `1204e6f74d8a010e6c6a575467a67aab54e3a58e`（[#961](https://github.com/prisena/prisena/pull/961)）。
按 [实施 map #912](https://github.com/prisena/prisena/issues/912) 和
[执行计划](storage-browser-execution-plan-20261029.md)，接续已有的 HD-3、HD-5、WP12h 工作树；
它们的原现场保留，最终组合位于本任务的 `storage-browser-resume` 工作树。
HDFS 的总体范围仍由 [实施计划](../HDFS_IMPLEMENTATION_PLAN.md) 与
[ADR-0245](../decisions/0245-activate-hdfs-roles-separately-and-gate-them-on-finite-evidence.md) 约束。

## 首轮组合实现

- **HD-3：opt-in Connection Check。** 接通 Host 获取与 NN 认证/保护事实的生成 wire 和界面；旧路径继续拒绝。
  解锁等待从原聚合账户预留队列和字节，覆盖解锁、运行时启动及 registry 等待，随后同步交接到有限操作。
  人工解锁不占 15 秒网络期限。结果只对应原 owner/Revision，旧 Revision 的成功提示不再残留。
- **HD-5：内部浏览 Runtime。** 补齐真实 NN actor、原账户/通道预留、取消与退役。
  修复 Check/浏览获取顺序、准备槽通知、取消时的占位释放、KDC 字节预检，以及根/子目录状态的最后引用付款。
  这还不是 HD-6 的应用浏览接线。
- **WP12h：SFTP/FTPS Open Copy 文档与验收包。** 同步实际行为、证据边界、隔离 profile、按 Binding 的并发限制和按实际字节数计算的配额步骤。
  [WP12 记录](storage-browser-sftp-ftps-reading-verification-20261101.md) 保留历史协议证据与未测项。
- **全量检查发现的 SFTP 修复。** Relay 交接实际 owner 时，顺序快照会把一个许可报告为零次或两次。
  改为每项工作持有零报告 share，单独保留唯一报告位置，最后一次真实退出才析构 owner。
  确定性测试覆盖两个原故障，以及提前丢弃报告、并发退出、空列表和已退出列表。

依赖版本、Cargo 锁、冻结的 Browser contract/wire、资源上限与默认路径开关均未改变。
Host Check 的新 wire 由 Rust 生成；组合时补齐了 HD-5 失败类别的界面映射。

## 首轮独立评审

| 轴 | 发现 | 处理 |
| --- | --- | --- |
| Standards | ARCHITECTURE/SECURITY 的 HDFS 当前状态与新入口不一致 | 同步 opt-in Check、生命周期及剩余限制 |
| Spec | 解锁前配置复制与等待未受原队列/字节准入约束，后续 handoff 仍有付款空档 | 无复制路由、付费 waiter、跨 runtime/registry 等待保留并同步交接；复评关闭 |
| Spec | 旧 Revision 的全局成功提示可能继续显示 | 使用 Revision 绑定的结果面板，覆盖两个到达顺序；复评关闭 |
| SFTP 追加复评 | 交接期间漏报/双计与最后实际析构 | 唯一报告机制与真实退出 share；独立复评无剩余 P1/P2 |

## 首轮自动验证

环境：macOS 27.0.1 / arm64，Rust 1.98.1，Bun 1.4.2。
调试构建复用已空闲的 HD-3 target；编译前更新组合树源文件时间，并核对编译路径来自组合树。
SFTP harness 使用组合树单独的 `target/sftp-protocol` release 目录。

| 检查 | 结果 |
| --- | --- |
| `cargo test --workspace --locked` | 4423 passed，0 failed，85 ignored；保留首次及第二次失败记录，见下文 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 通过 |
| `cargo fmt --all -- --check`、`git diff --check` | 通过 |
| `bun run build` | 通过，dist 无 Browser Mock recording |
| `bun test tests` | 2769 passed，0 failed，43037 assertions |
| `bun run wire:check` | 122 schemas current，3 generated outputs match |
| `bun run format-host:check` | 两种 macOS 目标上的 Host/schema 图均 engine-free |
| HDFS 独立进程检查 | 解锁队列、runtime join、真实 Runtime 列举、真实 Driver 列举共 4/4 通过 |
| SFTP 资源/Driver 单元检查 | 资源 7/7；Driver 127 passed、14 ignored |
| SFTP `run.sh --driver --only auth/cancel/cleanup --keep-image` | 认证 2、取消 6、清理 2 个场景（各含 baseline），全部通过 |

全量套件中的 ignored 不算通过；上表四项 HDFS 检查另行显式执行。
编译中保留了已有第三方文档/导入警告，以及大型测试二进制的 compact-unwind 链接警告；没有修改第三方来源或压制这些警告。Cargo 另提示已锁定的 `proc-macro-error2` 存在未来 Rust 不兼容项；严格 Clippy 命令退出码为 0。

### 保留的失败与环境准备

1. 三份 ignored Delta Parquet 测试文件缺失。用仓库原有 `recording_part` 原样生成，逐一核对日志声明大小
   （1504、1518、1518 字节）；临时生成器已移除，没有重录 tracked mock 或改 canonical Parquet。
2. 第一轮 workspace 在 HDFS 测试工厂出现 36 个 `NotFound`：它假定仓内 `target/` 存在，外部 `CARGO_TARGET_DIR` 不满足此假定。
   用旧二进制在该目录不存在时复现单条失败；改两处 test-only 工厂为 `TempDir::new()` 后，同条件单条通过。
   保留默认并发，没有更改生产行为或额度。
3. 第二轮 workspace 捕获 SFTP 许可报告为零的竞态。原网络用例重复 12 次均通过，说明随机重复不足。
   随后在真实资源聚合接缝加入可控析构/采样交错，两个测试分别稳定得到零次和两次；修复后均为一次，第三轮全量通过。

## 协议证据与清理

HDFS 使用已有 HD-8 `browse` fixture，仅回环端口与本次生成的虚构身份。
两个列举测试分别读到 21 个中英文名称、三批结果及正确的 Java 有符号字节顺序，并完成真实退出/原账户结算。
最终审计差异：外部 `getFileInfo` 2 次、`getListing` 6 次、`auth-conf` 2 次；无文件 Open、无 DataNode 读取、atime 变化为 0。
组合 Core 测试二进制 SHA-256：`aa3e40ae5691904f2919196480e6ef7e03a0b433cfd57dbfe0f3e1c8105ab28c`。
这仅为组件/协议证据，不是 App/Worker 原生接受。

HDFS `down` 确认正常退出、容器/私有状态不存在、keytab 删除、端口释放。
三个 SFTP harness 正常退出；其专属容器均已不存在，脚本清理了各自生成的凭据。

首轮组合变更中 47 个源码/生成文件的路径→SHA-256 清单（按路径排序、紧凑 JSON）的摘要为
`c3c733bd9c4ac8409e0a9d7473bd9024d9b62e3f980b3aea06a3f32bbc3e5c71`。
日志和非秘密结构化结果保存在本机 `/private/tmp/prisena-resume-*`；该摘要不代替 Git commit 或原生验收。

## 发布复评与合入（2026-11-02）

用户随后明确要求创建 PR 并合入。按一工作包一 PR 拆分，使用普通合并接入前置主线，没有强制推送。

| PR | 内容 | 合入提交 |
| --- | --- | --- |
| [#962](https://github.com/prisena/prisena/pull/962) | SFTP 许可唯一报告与实际退出 | `dc8e9956` |
| [#966](https://github.com/prisena/prisena/pull/966) | CR-4 / ADR-0246，显式 Ready 拒绝的原 owner 移交 | `9e67c02d` |
| [#963](https://github.com/prisena/prisena/pull/963) | HD-5 Runtime、原账户与真实 actor 拒绝策略 | `05d76697` |
| [#964](https://github.com/prisena/prisena/pull/964) | HD-3 opt-in Connection Check | `da3c44c1` |
| [#965](https://github.com/prisena/prisena/pull/965) | WP12h 与本记录收尾 | 本文所在文档 PR |

发布前的独立 Spec 复评发现另一处 P2：NativeNameNode 的 Drop 只请求停止，但通用 Ready 拒绝直接返回 `retained: None`，使 Scheduler 先报 Released；原 HDFS 账本虽然仍付费，quarantine 看不到尚未退出的 actor。
[ADR-0246](../decisions/0246-retain-prepared-work-through-storage-browser-rejection.md) 通过正式 CR 修正这一假设。Prepared/PreparedOperation 的必填静态 hook 统一处理算术、Core 与 begin 拒绝；idle 路径仍同步释放，actor 路径传递真实 owner。Raw Drop 不是 Scheduler 移交。wire、来源权限、依赖与上限没有改变。

HD-5 的实际接线先用 `retire_gate` 复现 `retained: None`，再在 acquisition 前由原账户预付单个拒绝 Box 的控制存储。显式、算术和 begin 拒绝均保持真实 actor 在 quarantine 中直到 join；正常 begin 退还未用 quote，观察者的控制付款不计入自身活性。4 项回归通过，独立复评关闭该 P2。

发布验证：

- CR-4 独立树：1321 项 Core release 测试通过、45 ignored；严格 Clippy、120 个 schema、3 个生成输出及格式检查通过。
- HD-5 最终 head `0695f3125f8c93c020c954a366f6766c83b5e693`：全 workspace 4424 passed、0 failed、83 ignored；严格 Clippy 通过。真实 HD-8 Runtime/Driver 两条列举测试重新通过；外部仍仅 2 次 getFileInfo、6 次 getListing、2 次 auth-conf，无文件 Open、DN 读取或 atime 变化；fixture 正常清理。
- HD-3 最终 head `855393922ecae05d2f50bc4e66ae138f65d8b5dc`：全 workspace **4430 passed、0 failed、85 ignored**；Bun **2769 passed、0 failed**；前端生产构建、全量严格 Clippy、122 个 schema/3 个生成输出、Host 图、格式与 diff 检查通过。全局解锁队列和 runtime/thread join 又各以独立进程显式通过。
- 文档 PR 的所有代码与已合入的 `da3c44c1` 相同；文档本身不能产生另一份 native acceptance。

### 原生验收的实际边界

在 `124fad5b` 构建了标准 Tauri debug `.app` 与匹配的默认 Parquet Worker（build `01458e2555e4e116`），使用独立 identifier `app.prisena.sb-resume-hd3-20261102`。这是 CR-4 前的构建记录，不代表当前主线原生验收。

浏览器控制仍被 Work 设置禁用；原生 app 控制可发现系统，但实际打开测试包时，工具报告 Mac 已锁定且自动解锁暂停。用户明确回复“暂时无法解锁，继续处理代码”。因此 UI smoke、正向 keytab/vault 输入、HDFS Check 成功/认证暂停、外观/键盘均记为**未运行**；没有输入新密码或凭证，没有绕过锁屏。已恢复测试前保存的 Prisena 窗口偏好；独立 profile 保留以供后续 owner 验收。

这些源码 PR 沿既有 opt-in candidate 流程合入，不标记 C1/WP-H2 或 owner native 已接受，也不满足 WP-F/WP-L 的默认切换门。

### 解锁后的后续证据

用户随后解锁 Mac。[限定范围的 HD-3 原生记录](hdfs-connection-check-native-verification-20261102.md)
保留了真实导入、Check、重启/替换、认证暂停/显式恢复、legacy 对照和清理。
用户明确选择 Default key，弱保护警告可见；该轮未执行 Master password 路径。
原生运行发现的共享设置 Revision 刷新问题由 [#967](https://github.com/prisena/prisena/pull/967)
修复，先以 3 项测试复现、再通过 2772 项前端测试和真实原生重验。
这不改写上面的锁屏历史或关闭完整 C1/WP-H2、HD-6/Reader、WP12 或默认切换门。

随后另行执行的 [Master password 原生记录](hdfs-connection-check-master-native-verification-20261102.md)
绑定 `2d5e68a9`：原生导入、锁定/取消/解锁、重启复读、三项服务端拒绝与显式恢复、
每分钟 12 次 Connection Check 的预算和清理均有实际观察。它还纠正 fixture
把缺失 ETYPE-INFO2 打印为空列表的歧义，不改变应用认证政策，也不替代完整 vault/展示矩阵。

## 仍未完成

- HD-6 的 Mounted Root Check、Root/应用浏览接线与对应原生验收。
- HD-7 自动校准等待 WP-H2 原生验收；可选的 HD-9 主机名解析仍未实现。
- HDFS Reader/Open 的后续 HD-10、HD-12–16，以及之后的 Preview/SQL 阶段。
- WP14 的被动远程表布局提示。
- WP-F 默认切换及 WP-L 清理仍需要 owner 的 Local/S3 原生证据；本轮没有改变开关。
- HD-3 的完整 vault/展示矩阵及 WP12 的原生验收。HD-3 Default key 与 Master password 的已执行子集分别由上面的记录覆盖。
  自动测试与 Browser Mock 不替代这些证据；执行入口见 [Local Acceptance](../LOCAL_ACCEPTANCE.md)。
