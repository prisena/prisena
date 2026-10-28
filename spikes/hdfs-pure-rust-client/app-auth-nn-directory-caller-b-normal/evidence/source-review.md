# Caller classification b NN 正常目录 cohort：独立运行前源码审阅

审阅 source：`/private/tmp/prisena-app-nn-source-caller-b-cea23`；compact package：`/private/tmp/prisena-app-nn-package-caller-b-cea23`。实际 worktree HEAD 只读核对为 `cea23ba8ffa81d06bed2af6fe714236d1fd9659e`。frozen index SHA-256 为 `494e575fc0bf3c11b0945f4ac8366acd843f3e412132fddc5e71928470ece9c5`；package 中的 index 与 source 精确相同。

结论：未发现具体 P1/P2。此结论来自新 source 的独立限定差异/字节/白名单审阅，发生在新构建、认证或正常 runtime 之前；不是给旧结果换名。它不授予完整 native source/cohort 或 16 MiB 实体内存资格。

## 核对范围与精确身份

235 个声明 inputs，209 个 Root binding、26 个 unmapped；输入 7,064,585 B，含 index 共 7,108,140 B，小于原 8 MiB cap。新增/移除 alias 均为零；index 中变动只在 account/caller、三份 controller、明确记录的 provenance/selected metadata 和 producer。provider 原 source/testdata 的声明 identity 不变，本次没有读取其语义。没有访问停用 sasl-gss 路径或 raw runtime/auth/service logs。

- 新 frozen account 与已独立审阅的 classification-b candidate 相同，也与 actual Root Core account 逐字节相同：`a250f7e751b760432cf56347522130b779ea753958d9bd4358300646d15cb126`。
- `owned.rs` 精确等于已审 classification-b normal overlay：`3e3171d2cc8272864a02cadd41daf1bffec5f662c195b4e5a057a8f2b7bf52f1`。
- `main.rs` 在已审 b caller 上仅多出两行、四个固定 public 字段：`0480973d488f97ac44c19a3e2ab633c3373118fd0f940edcb3e8f62aaed0d76f`。原配置付款、整 256 KiB mixed future/task=1、输入/control/IO 所有付款和原成功前 retirement gate 未另改。
- builder 相对旧 `7a9f-b` 只有 account SHA 常量变更：`8e34f8eeb659c63f84436fef8c78c57a4ee94efaa1d72549ff55e26d81215a2e`。
- runner 相对旧 `7a9f-b` 也只有 account SHA 常量变更：`c82a8998bda11f4611f7087fa3157fa6cc33e4dca6974b3288c238b6941d0e74`。
- fixture 相对旧版本仅将上述四个固定字段加入严格白名单：`92cd487a8604e13f1cb85b85f6985aa8fcf782071e0d5b9811e7fcf787f2db5c`。

## 资源与协议语义

原 OperationAccount 仍在配置/keytab/runtime/KDC 前创建，保留原 15 s deadline。新 typed Kerberos admissions 沿同一个原 reserve_live，同时支付 Job/aggregate bytes 与 caller Kerberos quote，整 root future 仍只计一个 task。专属 KdcAllowance 的原 Rust+mutex selected quote 也同额进入 Kerberos；没有保持此前已知的控制 quote 漏计。

socket 的原 2 MiB +16 KiB 总 quote 不减，拆成 2 MiB Job/platform 与 16 KiB Job+Kerberos Rust owner。两 permit 均在 TcpSocket 创建前获得，真实 socket/connecting/stream owners 后创建、先销毁；reply/mapped backing 保持其独立 original owning payment。新增 permit bookkeeping 由原 routine 另付。原 struct、cap/count/assignment、16 MiB Kerberos/128 MiB operation/256 MiB aggregate、provider 10 MiB numeric Working selection、原 deadline/actual IO/EOF 和 Drop/release-failed 检查均未被此源差异放宽。

auth/lib.rs/NN 调用、有限 oracle、Check 的 0 application RPC、随后 getFileInfo/getListing 两次 RPC、entry literal path、实际 byte/logical/entry counters 与成功前 owner retirement 流程没有修改。新输出仍不宣称 file body/DataNode read、vault、Reader、Parquet 或 SQL。

## 控制器、来源与公开结果

builder 仍只做离线 locked build，不执行 binary；固定 image/network-none/readonly source 和 root、精确 mounts、原限额/真实 wait/remove/absence 和完整 source/root-reference before/after checks 不变。runner 将实际 build receipt 的 sourceBefore/sourceAfter、applicationInputs、binary identity 与新冻结来源比较；旧 binary/build receipts 无法只凭同名 v1 schema 冒充新 cohort。两个 controller 还要求精确新 a250 account 和不变 provider inventory。Root 所有绑定文件的 committed-byte identity 是 freeze/assembler 的单独记录；本审阅没有把它扩称为完整 App/Worker build identity。

新 success 白名单经静态 AST literal 分析为 35 fixed +18 bounded counters +2 dynamic =55 字段，failure 仍是精确 3 字段。增加的值为 revision `b`、selected caller quote charged=true、complete native classification=false、prior macOS complete proof inherited=false；main 与 fixture 精确一致。原 counter/type/correlation bounds、owned child wait/normal stop、容器最终清理和只输出固定 scalars 的流程未改。没有把任意错误文本、keytab、ticket/session key 或私密 stdout/stderr 放进新结果。服务 stdout 在 fixture 内部扫描固定 control marker 的旧实现不变；reviewer 没有读取真实日志，也不把这描述为控制器完全不打开 stdout 文件。

71 个 normal registry identity/checksum 静态比较均在 application lock 中，normal 78-package lock 与 root lock/manifest没有变化；四个完整 selected tree 的记录 hash 匹配且仍小于原 1M 界限；macOS/Linux selected provider branches 分别逐字节相同。host-only syn fold/visit 对齐和首次真实比较失败历史保留。package README/provenance 明确不继承旧 normal PASS 或旧完整 macOS Working/source proof。

## 仍未完成的资格

新 helper/private-field/caller/future/socket-local/source/compiler/features/cohort 需要新的 source/codegen/实际 normal evidence；本审阅没有产生任何 runtime PASS。完整 NN Control/frame/handshake/GSS scratch purpose map、opaque runtime/platform/kernel/thread/allocator/RSS、native Host/Reader confinement 和 credential/source authority、真实 Job account-zero、vault 和 App Open/Preview/SQL 仍未闭合。不能因 selected 付款正确就宣称完整 native 16 MiB memory 或安全采用；停止的异常/fault/replay/tamper/stress/sanitizer gate 没有恢复或替代。

仅执行自有静态文本/AST/hash/lock 比较和只读 HEAD 核对；没有调用目标代码、Cargo/codegen/tests、Docker、认证、网络或 native/runtime，没有修改 Root、冻结源或旧 receipts。
