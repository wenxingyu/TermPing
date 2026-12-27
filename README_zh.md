# TermPing

[English](README.md)

TermPing 在 AI 编程任务完成、失败或需要用户输入时发送通知。Rust 可执行文件提供独立 CLI 和可选的单用户 Daemon。桌面端使用 Tauri 和 React。已打包版本运行时无需 Node.js。

支持 Claude Code、Codex、Gemini CLI、OpenCode、ZCode、DeepSeek Harness、Grok CLI、Antigravity 和 Herdr。Watch 模式可读取 Claude、Codex 与 Gemini 会话日志。可按来源选择桌面通知、声音、Webhook（飞书/Lark、钉钉、企业微信及通用 HTTP）、Telegram、SMTP 和 Gotify。AI 摘要可独立启用。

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

在「通知通道」设置接收方式，在「任务来源」选择工具和耗时阈值，然后前往「通知概览」点击「测试提醒」。如果使用 .env 保存凭证，请将对应的凭证输入框留空。表单中填写的凭证会以明文写入本机 settings.json。

「通知概览」显示近 24 小时内最近 500 条投递记录。点击记录可查看各通道的发送结果。数据目录下的 `daemon/history.sqlite3` 只记录来源、事件类型、时间、耗时和通道状态等元数据，不保存任务正文或凭证。每次写入新记录时清理过期数据。

可用 `termping watch --sources codex` 监听历史会话文件，用 `termping daemon start` 启用持久化队列。Windows 文件名为 `termping.exe`。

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
