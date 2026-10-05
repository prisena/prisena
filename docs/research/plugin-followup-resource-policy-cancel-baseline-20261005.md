# B2 CPU取消后的同Session恢复：有界前基线对照，2026-10-05

结论：`cancel -> same-Session COUNT -> sourceChanged` 在B2前的真实Worker中可重复，不能归因为本次资源策略回归。B2关闭与开启共享容量也各复现3/3；三组各线程1/2/4的取消都真实形成。未取消控制与重新Open后的COUNT全部正常。没有在#596放松源Revision fence或混入生产修复。推荐另一个小followup定位取消与真正来源失效的类型边界；本报告不宣称已定位到原生Worker内的具体读取失败。

## 配对与可复现路径

- 前基线main `ff2e7d311cc10c5e6c42968161dea8a4e548ecd2`；只读历史execution checkout `018732c7a5f469aba0faf0d51e7563608a3be7b0` 的 `crates/`、`plugins/`、Cargo清单/锁、build-configs、build-worker脚本对main无生产diff。
- 前基线release Worker SHA `7b59fdba0c6691b7fa07237e3435f9aaca20c06a99376b8131ff101e6c949a66`，buildId `b1a7b7de12888ca2`，describe SHA `c6ef7a9d38083ed422a5b7e77e64f7f23690be97d0e70e4d46a9696279f8101d`。
- B2 release源 `03d983c0ce0f72c44c775f5890553b5171045bad`，Worker SHA `949f73053d752ad84f308dfe28a190f464fed485a8d69beb8df048a8e8f2d71f`，buildId `9ad0b5b005401080`，describe SHA `502d6399aa92a28646167c97cbd16e9e5f66ebefb427fb61ca4555c589bb88b8`。本轮修复后的新app独立绑定，不将这一旧样本重标为新二进制。`4ed3854f`只改资源控制声明scope与SettingsWindow采纳，`3ec7f733`只加强测试；资源engine/scheduler/reader生命周期未变，因此本对照适用于B2资源语义，不冒充新app取消复测。
- 同一ignored独立Rust harness SHA `4a545fc20d245ae0766d6bc35bd8b840a9b867faa26d65bb159bc44082ed993f`；两个harness分别链接已锁定的前基线或B2 Host/core/contract/DataFusion archives。archive SHA和完整rustc命令在 `compile-bindings.json`，二进制SHA在 `bindings.json`。没有用新Host/descriptor驱动旧Worker，没有改历史工作树/缓存/二进制/JSON，没有新增Cargo集成target或重建整个基线。archives是编译时绑定；本任务缓存后续重建后不可把新的archive当旧库。compile.py检查捕获时SHA并拒绝错配；可直接执行保留的独立harness，若需重编则应在匹配源码的独立target恢复完整graph。
- 真实 `describe -> FormatCapabilitySupervisor -> native confined spawn/Hello -> FormatWorkerRegistry -> Workbench accept/Open/claim -> prepare_session_query_with_settings -> Job channel -> terminal/result claim -> shutdown/reap`。不涉及Mock、WebView、picker或hold/fail；不是协议拒绝或模拟异常。

```sh

# 已保存的harness独立完整；worker、fixture、输出均传绝对路径；模式必须用自己的匹配harness。
target/resource-evidence/cancel-baseline/probe-baseline \
  /Users/xunixhuang/Source/mine_project/prisena/target/followup5-execution-worktree/target/execution-release/release/prisena-default-worker \
  /Users/xunixhuang/Source/mine_project/prisena/target/runtime-probe-fixtures/representative.parquet \
  "$PWD/target/resource-evidence/cancel-baseline/baseline-repeated.json" --require-recovery
# B2使用 probe-b2 + 本任务resources-release Worker；另一个输出加 --shared。
```

`--require-recovery`在保存观察并关闭Host/Worker后断言同SessionCOUNT成功，当前三组都以101判红。热harness每组约几秒，是可真实判红的入口，而不是顶层future/读失败机制演示。先前相对路径和沙箱native启动失败属于setup失败，未运行用例；改用绝对路径和获授权的本地native执行后形成实际观察。

## 固定形成条件与结果

Fixture为32,768行、128列代表性Parquet，SHA `d0c4c7c67e0ed02a733239ba5644ccd0bbc537a92d93fb64b113d708a32386f9`，字节 `14727510`。与既有manifest SHA一致；最终读取SHA不变，inode/device/mtime/ctime在bindings，ctime为2026-10-04晚间，早于本轮所有调用。canonical fixture未改。

```sql
SELECT COUNT(*) AS pairs
FROM data a JOIN data b ON a.c00 % 4 = b.c00 % 4;
```

两版本均queryConcurrency=2、targetPartitions=1，k=1/2/4逐个，原perQuery memoryLimit=null/diskSpill=true/Query timeout=null。每k有独立合法never-canceled Session与cancel Session；先完整CPU查询并检查268,435,456，再控制COUNT32768。看到Running后停留200ms，再次确认仍Running才cancel；观察Canceled终态后在同SessionCOUNT，再新Open不同合法SessionCOUNT。三组每组9个Session，未绕过一Session一Query约束。

| 配置 | 实际取消 | 未取消CPU/COUNT | 同Session COUNT | 新Open COUNT |
| --- | --- | --- | --- | --- |
| pre-B2，shared不存在 | k1/2/4均Running→Canceled | 全部268435456/32768 | 全部Failed/sourceChanged | 全部Succeeded/32768 |
| B2，memory/units=null | k1/2/4均Running→Canceled | 全部268435456/32768 | 全部Failed/sourceChanged | 全部Succeeded/32768 |
| B2，memory=256MiB，units=k | k1/2/4均Running→Canceled | 全部268435456/32768 | 全部Failed/sourceChanged | 全部Succeeded/32768 |

B2开启共享这一单变量不改变症状；默认关闭共享与前基线完全相同。每组是一次观察，没有把1ms采样时刻/后台编译负载下的3–18ms取消尾部时间当性能改进。这里的重新Open成功只是独立恢复路径，不把它叫同Session恢复。

## 可证伪假设与归因界限

1. **既有读取失败退役来源**：JobReadBudget的read admission/completion可返回typed canceled；WorkerParquetReader::read_range将每个read_inner失败送入record_failure，后者无条件invalidate_subject，并在同一个ParquetSubject共享的AtomicBool上退役live reads。prepare_reader/ensure_unchanged在下一Query首先检查这一位，映射为sourceChanged。这与9次观察一致。源码参考 `plugins/formats/parquet/native/src/source.rs:110,140,492,519`、`crates/prisena-format-worker-runtime/src/job.rs:446,463`、`crates/prisena-parquet/src/lib.rs:155,162,943`、Parquet adapter `lib.rs:651`。实际release Worker未加观察日志，不能指认究竟哪次admit/complete/guard失败触发了该位。
2. **B2 plan/runtime/account清理顺序是新增原因**：本次引入的exact-plan释放和drop(table)/runtime/account零检查可能影响并发收尾。但前基线没有B2这些新路径也3/3出现同一症状；关闭/开启B2共享也相同。因此B2不是这个缺陷出现的必要条件。不能由此证明所有取消时机和查询都没有任何回归。
3. **探针/SQL/参数/Session复用/过早COUNT不同**：同一个harness源分别链接匹配库，固定相同SQL/分区/k/实际Running确认/200ms；每k独立Session，COUNT在Host看到真实Canceled后提交；never-canceled和reOpen控制通过。排除了先前污染Session复用、未形成取消、hold/fail或握手失败假阳性。

最小独立followup应先在真实reader的typed cause链加test-only观察，覆盖取消的read admission与late completion、成功guard验证，以及真正文件Revision变化/权限退休。再判定哪些非完整性失败可保持原Session有效；实际sourceChanged/read corruption/authority revocation仍必须退役。为修复先保留本真实CPU取消→同SessionCOUNT红环，并添加确实改变文件Revision的拒绝反例。不能仅以canceled结果跳过Revision检查，也不按字符串解析决定源是否安全。

## 样本与隔离

Ignored evidence根为worktree `target/resource-evidence/cancel-baseline/`：
- `baseline.json`，SHA `c266c07a4cdd0afbfe06c6b57bca24b6fbb1680397ff0feb6d56c818cf114117`，写入 `2026-10-05T19:10:31.001488+08:00`。
- `b2-off-red.json`，SHA `af12e7159afe04fa2ff079580f899e42d14274332569908033b92d043c222799`，写入 `2026-10-05T19:09:31.925773+08:00`。
- `b2-shared.json`，SHA `91df753d747613096f4fd229730cc0811c98cfcaa7fd583d57ed7a9ff3b83cb5`，写入 `2026-10-05T19:11:24.026195+08:00`。

保留compatible harness二进制、archive编译时摘要和历史release Worker；harness临时文件只在本任务ignored树，raw数据未覆盖既有B2或#595样本。全部调用shutdown后再断言；最终进程/正式app/normal debug/canonical核对见本阶段新交付记录。
