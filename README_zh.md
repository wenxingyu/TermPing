# TermPing

[English](README.md)

TermPing 在 AI 编程任务完成、失败或需要用户输入时发送通知。Rust 可执行文件提供独立 CLI 和可选的单用户 Daemon。桌面端使用 Tauri 和 React。已打包版本运行时无需 Node.js。

支持 Claude Code、Codex、Gemini CLI、OpenCode、ZCode、DeepSeek Harness、Grok CLI、Antigravity 和 Herdr。桌面端的文件监听默认关闭。开启后可读取 Claude、Codex 与 Gemini 的会话日志。重启或保留配置重装后会恢复上次的开关状态。可按来源选择桌面通知、声音、Webhook（飞书/Lark、钉钉、企业微信及通用 HTTP）、Telegram、SMTP 和 Gotify。AI 摘要可独立启用。

## 快速开始

将 CLI 所在目录加入 PATH，或直接运行桌面应用旁的可执行文件。

Windows 桌面程序为 `termping-desktop.exe`，命令行工具为 `termping.exe`。默认配置目录为 `%APPDATA%/termping` 或 `~/.termping`，可用 `TERMPING_DATA_DIR` 和 `TERMPING_ENV_PATH` 分别指定数据目录和环境文件。切换前请用旧版卸载已注册的 Hook，然后在 TermPing 中重新安装。若要沿用设置，可手动复制 `settings.json` 和 `.env`。

```sh
termping paths
termping env-status --create-example
termping hooks status
termping hooks preview --target codex
termping hooks install --target codex
```

安装或更新后，在终端运行 codex，输入 /hooks，审核并信任 TermPing 的四条命令，然后完全退出并重启 Codex。 UserPromptSubmit 开始计时，Stop 按耗时阈值提醒。PermissionRequest 提醒权限审批，PreToolUse 仅匹配提问工具。配置保存在 CODEX_HOME/hooks.json（默认 ~/.codex/hooks.json）。

在「通知通道」设置接收方式，在「任务来源」选择工具和耗时阈值，然后前往「通知概览」点击「测试提醒」。如果使用 .env 保存凭证，请将对应的凭证输入框留空。表单中填写的凭证会以明文写入本机 settings.json。

「通知概览」显示近 24 小时内最近 500 条投递记录。点击可查看标题、正文和各通道的发送结果。标题和正文默认以明文保存在本机数据目录的 `daemon/history.sqlite3`，可能包含敏感信息。在「系统设置」中关闭「保存通知内容」后，新记录仅保留投递元数据。每次写入时清理过期和超量记录。

Windows 完成弹窗支持 Markdown 标题、加粗、列表和代码样式。Windows 和 Linux 的完成卡片最多预览约 320 个字符，实际可见行数取决于屏幕空间。开启「保存通知内容」后，可在「通知概览」中点击完成记录查看已保存的正文，包括表格、引用和代码块。链接和图片只显示文字，不加载外部资源。

可用 `termping watch --sources codex` 监听历史会话文件，用 `termping daemon start` 启用持久化队列。Windows 文件名为 `termping.exe`。

## 提示音和 Linux 桌面卡片

在中文界面的「通知通道 → 声音 → 设置」中开启「语音播报」，关闭「使用自定义提示音」，即可选择小何（默认）、小天、鸡汤妹妹、春日部姐姐、亮嗓萌仔或云舟。每个音色都能试听 9 个工具的「已完成」和除 Herdr 外其余 8 个工具的「需要确认」。「语音开头缓冲」适用于所有工具和音色的内置语音，试听和通知共用此设置。默认 500 毫秒，也可选 260 或 700 毫秒。录音均带和弦尾音，可离线播放，无需 API Key。英文界面、其他提醒或录音无法播放时使用系统语音。详见[音频来源](crates/notify-channels/sounds/README.md)。

在「通知通道 → 声音」中，自定义 WAV 优先。关闭语音播报后可只播放「琉璃」（默认）或「水滴」，对应的 `channels.sound.tone` 为 `glass` 或 `drop`。「试听」只播放选中的提示音，「播放测试」按当前设置模拟 Claude 完成提醒。两者均不触发其他通知通道。

Linux 内置语音和提示音优先使用 PulseAudio 或 PipeWire 的 PulseAudio 兼容服务。自定义 WAV 和备用播放使用 paplay、pw-play 或 aplay（仅音量 100%）。系统语音使用 spd-say。

Linux 在 X11 或 XWayland 下使用内置 Rust 卡片，沿用 Windows 的来源图标、状态色和布局。卡片默认保持显示，可在高级设置中按事件调整停留时间。开启「点击通知切回工作界面」后，Hook 通知优先按来源窗口 ID 定位，再匹配启动任务的进程及项目目录名。仅监听文件时，按项目目录名匹配窗口标题。找到唯一目标后，点击卡片正文或「返回工作区」可尝试切回该窗口，无法区分多个候选时显示「知道了」。此功能不切换终端内的标签页。点击右上角的 × 可直接关闭卡片。原生 Wayland 窗口可能无法被激活。

Linux 卡片内置精简版思源黑体 [TermPing Sans](crates/notify-channels/fonts/README.md)，覆盖常用简体中文、英文、数字和标点。生僻字和其他未收录的字符由系统字体补充。

显示卡片无需安装外部工具。Debian / Ubuntu 可按需安装 `pulseaudio-utils` 播放音频，安装 `libnotify-bin` 启用备用系统通知。无法显示卡片时回退到带状态图标的 `notify-send` 系统通知，按钮和停留时间受桌面环境限制。

## 构建与验证

```sh
cargo build --locked --release -p notify-cli -p notify-sources --bins
cargo test --locked --workspace
npm ci
npm run typecheck
npm run build:runtime -- --debug
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

Windows x64 宿主可用 `npm run dist:windows` 生成 NSIS 安装包。其他目标、配置复用、Hook 迁移和升级回退见[安装指南](docs/installation/README.md)。[P7 报告](docs/migration/P7-release-report.md)列出已验证产物、兼容差异及跨平台待验项。

## 文档

- [架构](docs/architecture/overview.md)
- [性能与复现命令](docs/performance/README.md)
- [迁移与上游兼容性](docs/migration/P7-compatibility-matrix.md)
- [故障排查](docs/troubleshooting/README.md)

项目以 ZekerTop 的 AI CLI Complete Notify v2.20.0 为兼容性基线，采用 ISC 许可。[原项目](https://github.com/ZekerTop/ai-cli-complete-notify) · [许可证](LICENSE)
