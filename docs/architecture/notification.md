# Notification

## P4 当前实现

CLI 通过 `notify-channels` 提交一次通知并等待投递报告。公开的 `submit` 返回 `DeliveryTicket`，调用方可在其他工作完成后取结果。每进程最多 32 个待处理请求和 4 个正在分发的请求。单次请求的内置渠道并行运行，Webhook 同渠道按 URL 顺序发送。受限队列已满时返回 `WouldBlock`。P1 的持久化 Claim 覆盖整次投递。CLI、Daemon 与桌面测试共用 `notify-daemon::deliver_note` / `deliver_event` 完成 watch 确认门槛与投递，避免各入口重复策略判断。Daemon 以 4 个有界投递 worker 并行消费 outbox；Standalone Watch 使用 2 个本地投递线程，避免单个慢渠道阻塞后续事件调度。

| 层 | 行为 |
| --- | --- |
| Routing | 继承 P0 的 Source、阈值和渠道开关，Webhook 优先使用 Source ENV、Source 设置、全局 ENV、全局设置，最后检查旧 Feishu ENV。 |
| ChannelAdapter | 内置 HTTP、SMTP 和平台实现通过统一请求与结果工作。Telegram 单独提供只读 `getMe` / `getChat` 检查。 |
| DeliveryTicket | 队列接收和渠道结果独立。渠道报告 `not_sent`、`sent`、`confirmed`、`rejected` 或 `unknown`，Webhook 另包含脱敏的目标索引、格式、HTTP 状态和尝试数。 |
| Retry | Webhook 最多两次 HTTP 429/5xx 补发，使用同目标的稳定幂等键。网络结果未知时停止补发。Telegram 仅在业务明确拒绝格式后发送一次纯文本。其余渠道单次发送。 |
| Claim | 任一结果已送或对端结果未知时记入去重窗口（SQLite `state.sqlite3`，WAL/`synchronous=FULL`）。由此避免一次部分成功后的整批重发。明确的全失败释放 Claim。指纹归一由 `notify-types::fingerprint_key` 统一提供给渠道 Claim 与 legacy ingress；跨进程锁文件使用固定 4096 个分片，数量有界；旧 `state.json` 的账本首次访问一次性导入。 |
| Summary | 两个 worker 和 8 位队列。默认摘要预算为 0 ms，渠道使用可立即取得的摘要或原文。正数 `summary.deliveryBudgetMs` 显式恢复网络渠道的有限等待，桌面和声音仍立即启动。 |

平台侧采用 Windows 桌面卡片、macOS 系统通知或打包宿主桥、Linux Freedesktop 通知及 WSL 的 Windows interop。

Claude Code 的 Hook 和 Watch 完成事件会在桌面通知里显示本轮回复预览；耗时有数据时显示，Hook 从本轮用户输入计时。Stop 先读取会话文件末尾 256 KiB，未找到用户输入时逐步扩大至最多 16 MiB，跳过工具结果和子代理消息。会话文件中的最后一条助手回复与最终回复一致且工具调用已结束时，使用该回复的时间戳。否则使用收到 Stop 钩子的时间估算结束时间。Watch 使用会话记录中的轮次时间戳。Windows 和 Linux 的 Claude、Codex Hook 和 Watch 完成卡片优先使用会话标题，缺失时依次使用本轮输入、有效任务名或完成状态。副标题仅显示与标题不同的项目名。Claude 的会话标题取自 transcript 末尾的 `custom-title`（用户重命名）或 `ai-title` 记录，缺失时回退到 `~/.claude/sessions/<pid>.json` 中的会话名称。Claude Hook 同时安装 `Stop` 与 `Notification`：`Notification` 只把需要用户处理的 `notification_type`（`permission_prompt`、`worker_permission_prompt`、`elicitation_dialog`、`elicitation_url_dialog`、`agent_needs_input`）归一为待确认事件，忽略 `idle_prompt`、`agent_completed`、`auth_success` 等提示。使用系统通知时，Claude 通知的副标题行由会话标题与状态组成（`会话标题 · Claude 已完成/失败/需要确认`，无会话标题或与会话标题重复时仅显示状态），该行放在正文首行。待确认通知受 `ui.confirmAlert.enabled` 控制，当前默认开启（上游默认关闭），可在 Watch 面板关闭；关闭后 Claude 与 Codex 的确认提醒都不会投递。任务与耗时等字段随事件和通知结构化传递，未知或缺失时保持原有行为。预览直接使用会话内容，合并换行并限制长度，以适配系统横幅。

Claude 确认提醒优先使用 Hook 传入的请求 ID 或工具调用 ID 去重。没有 ID 时，从当前轮次的 transcript 中查找最近尚未返回结果的工具调用，忽略子代理记录。若也找不到工具调用，则按会话、通知类型、消息和轮次时间去重。

Windows 的桌面卡片跟随应用或系统主题。Claude 和 Codex 的完成卡片优先显示任务原文，副标题以来源和完成状态开头。确认和失败卡片把状态放在主标题，项目、任务和会话名称去重后显示在副标题。中文界面会翻译常见的 Claude 权限请求，保留工具名和自定义消息。

同一 Windows 登录会话中的 Hook 和 Daemon 通过当前用户专属的命名管道共享一个弹窗进程。卡片从工作区右下角向上排列，最多同时显示三条。空间不足时按接收顺序排队，最多等待 128 条，队列满时报告发送失败。最后一条关闭后进程退出。启用点击回焦且找到目标窗口时，点击卡片或「返回工作区」可切回工作区，右上角的关闭按钮只收起当前卡片。

在「系统」的「桌面通知停留时间」中可分别修改完成、确认和失败的停留时间。对应配置为 `channels.desktop.autoDismissSeconds` 下的 `complete`、`confirm` 和 `error`，单位为秒。默认值 0 表示保持显示，1 到 3600 的整数从卡片出现时开始计时。确认卡片还会检查本地会话日志，从请求之后开始读取，检测到对应结果、用户继续会话或同会话的后续完成和失败通知时自动收起。异步请求的接收回执不会触发关闭。无法读取日志时仍可通过按钮或超时关闭。

## P0 设计基线

默认沿用来源开关与阈值、global AND per-Source 渠道路由、通知类别、摘要内容选择及旧版标题和响应。对于旧 `force` 和测试直发保留边界。用户偏好的安全存储、重试预算和持久化策略属于后续设计评审。

| 阶段 | 合同 |
| --- | --- |
| Policy | 禁用/不达阈值/模式过滤/重复返回旧 skipped 原因；使用稳定 routing snapshot |
| Render | 结构化标题、正文、类别、来源、项目、持续时间和时间戳。每渠道独立模板和输出界限 |
| Enrich | 可选摘要有独立 deadline、并发限额和取消。桌面、声音可立即开始。依赖摘要的旧渠道在预算内等待，失败/禁用用原文并保留诊断 |
| Dispatch | 各渠道并行；Webhook 对 URL 去重，兼容模式保留同渠道 URL 顺序。网络、SMTP、系统通知可使用独立队列。跨 URL 并行属于后续评审项 |
| Finalize | 保留旧任意一渠道成功即完成语义与失败重入，但保存 per-destination 结果供诊断和重试。未知发送结果单独标识 |
| Report | CLI 用旧文本和出口规则，UI/IPC 获取 typed outcome、attempt ID 和脱敏错误 |

Webhook 原有 429/5xx 两次补发与 Telegram 格式拒绝后的纯文本回退分别移植。SMTP、Gotify、本地声音等保留其单次语义及本地 fallback；更通用的自动重试按策略版本启用。对限流、失败与取消制定总预算，避免慢渠道阻塞 dedupe lease。仅重试明确可重试且前次未成功的目标；对远端不支持 idempotency 的重复风险记录结果不明。禁止在日志、IPC 订阅和诊断中输出凭据或含 token 的完整 URL。桌面回调使用结构化窗体定位信息，其失败不重发通知。
