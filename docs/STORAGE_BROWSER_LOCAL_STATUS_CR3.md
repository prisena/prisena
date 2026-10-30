# CR-3 申请：Local 校准降级的 Status 原因

状态：**申请，待协调者按执行计划 §5.2 裁定；未改 contract.rs / wire.rs。**
本申请不改变 ADR-0238/0239，不申请依赖、来源、凭证或产品权限。

WP8 已在新路径启用 Local 的有界自动校准。非 `MNT_LOCAL` 卷不启动
FSEvents；启动失败也保留预算化校准。现有 Status 可准确报告
`BudgetedWhileActivated`、`CatchingUp/Stale/Observed` 和 Unknown 资格，但没有
“网络卷，不使用事件提示”或“watcher 不可用，使用校准”的专用原因。
`Observed` 只表示完成了一次观察，不是源屏障。用 `Paused(FeedGap)` 表示
仍在正常校准的目录会误导用户，因此 WP8 没有这样编码。

申请最小增量：给现有 `BrowserQualificationReason` 增加
`LocalNetworkVolumePolling`、`LocalWatchUnavailablePolling`，经现有
`BrowserNavigation.qualification.reason` 发送。协调者需确认这是否是合适的
字段；若应另设 change-tracking 状态，请由契约 owner 决定。生产者的资格
与恢复条件也需明确，不能把 watcher 恢复当作目录完整或源屏障。

若批准，必须同步 Rust 契约、schemas、生成 TypeScript/validators/constants、
`storageBrowser.*` 两种语言文案及消费者穷尽映射，并验证降级状态在持续
校准后仍可见；不把协议 ID、路径、cursor 或 provider handle 发进 WebView。
还需在真实 SMB/AFP/NFS 上执行 LOCAL_ACCEPTANCE 的 WP8 步骤。

当前保守实现只发送现有真实状态，保留原始名称和 Unknown 资格，不宣传事件
屏障。**网络卷专用降级说明尚未交付，不能以本申请视为 WP8 完整验收。**
