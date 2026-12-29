# 安装、升级与配置迁移

## 桌面端一键更新

在侧栏选择「系统 → 网络与更新」，或点击左下角版本号。3.1.8 和 3.1.9 的更新入口在「关于项目」，3.1.7 及以前的版本需手动升级一次。

- 「自动检查更新」默认开启，在启动时和运行期间每小时检查一次稳定版。关闭后仍可点击「检查更新」。
- Windows x64 安装版、Linux x64 AppImage 和已安装到本地的 macOS Apple Silicon 应用默认开启「自动下载更新」。关闭后可在发现新版时点击「下载并验签」。

下载后，应用会验证签名和版本号。验证通过后才会显示「安装并重启」。点击后应用先保存待写入的设置，再安装并重启。未点击时继续运行当前版本。更新包暂存在内存中，退出后会释放。

### 更新代理

三种模式只用于 GitHub 版本检查和更新包下载。通知通道、AI 摘要、监听和本地历史不受影响。

- 「跟随系统」默认使用系统网络设置。如果环境变量或 TermPing 的 `.env` 配置了 `TERMPING_UPDATE_PROXY`，优先使用该地址。
- 「手动配置」填写 HTTP 或 HTTPS 代理地址，例如 `http://127.0.0.1:7890`。地址保存在本机设置中。需要认证时请改用 `.env` 和「跟随系统」，避免将账号密码写入界面设置。
- 「不使用代理」绕过系统代理和 `TERMPING_UPDATE_PROXY`，直接连接 GitHub。

点击「测试连接」用当前选择请求更新清单并显示耗时，不安装或下载更新包。点击「保存代理设置」后，下次检查即使用新配置。浏览器打开的发布页面仍遵循浏览器自己的设置。

### 安装注意事项

- Linux AppImage 如果在代理环境下启动时出现 `WebKitNetworkProcess` 在 `libsoup` 内崩溃，可完全退出旧实例后，用 `GIO_USE_PROXY_RESOLVER=dummy ./termping-3.1.8-linux-x64.AppImage` 做一次对照（替换为实际文件名）。这只改变这次启动的 GIO 代理解析方式，保留 Rust 更新器和通知通道使用的代理变量。无需改动系统共享库或通知数据库。
- 请将 AppImage 放在当前用户可写的位置。macOS 请先将应用复制到本地再运行。
- Windows 便携版、deb 和单独安装的 CLI/Daemon 仍按原方式更新。若无法访问 GitHub 或验签失败，请重新检查或从官方发布页手动获取对应安装包。
- 桌面版升级不负责替换另行安装的 CLI。如果 Hook 指向其他目录，请用 `termping hooks status` 核对其路径。

### 发布维护

标签工作流在校验所有平台的构建产物后，用 Tauri CLI 对 Windows NSIS、Linux AppImage 和 macOS 应用归档签名。签名绑定版本号。发布前应核对 `latest.json` 的三个目标、对应包和签名文件，并检查 `artifacts.sha256`。应先使用测试环境做跨版本安装和重启验证。

签名私钥由维护者在仓库外保管，通过 GitHub Actions Secret `TAURI_SIGNING_PRIVATE_KEY` 仅传给标签发布的签名步骤。应用只包含公钥。请离线备份私钥，不要将其放入工作区、日志、发布附件或缓存。发布新公钥前需要使用旧密钥签署包含新公钥的过渡版本。

## 选择产物

| 产物 | 入口 |
| --- | --- |
| Windows NSIS | 当前用户安装。运行开始菜单中的 `TermPing`。安装版和便携版都使用 WebView2。 |
| Windows 便携 ZIP | 解压到固定目录，运行 `termping-desktop.exe`。保留同目录的 `termping.exe`。 |
| Windows CLI/Daemon ZIP | 解压并将目录加入 PATH。主命令是 `termping.exe`，`termping-hook.exe` 用于旧集成和独立收件箱。Daemon 通过 `termping.exe daemon` 提供。 |

Windows x64 的 P7 候选包为本地未签名构建。核对同批次的 SHA-256 后试用。CLI 和便携 ZIP 含第三方许可文本归档。评审 NSIS 时使用同批次的 `third-party-notices.zip` 和桌面 SBOM。

```powershell
Get-FileHash -Algorithm SHA256 .\termping-3.0.0-windows-x64-setup.exe
Get-Content .\SHA256SUMS
```

## 用户配置与迁移

1. 用旧入口执行 `paths` 和 `env-status`，记录 settings、状态及生效的 ENV 路径。备份数据目录和实际使用的 Source Hook/插件配置。切换到 TermPing 前，用原程序执行 `hooks uninstall` 卸载旧 Hook。先停止旧 Watch 和后台服务，避免两套引擎同时投递。
2. 安装或解压到固定路径，用新入口执行 `paths`。默认使用 `APPDATA/termping` 或 `~/.termping`。数据目录可由 `TERMPING_DATA_DIR` 显式定位。TermPing 不自动迁移旧版配置或 Hook。
3. 在同一用户数据根下复用 `settings.json`，或将其复制至新根。旧配置读取时会归一化，通过保存写入 v2 配置。遇到迁移内容时保留原文件字节备份及未知字段。用 `env-status` 核对首个生效的 ENV 文件。旧版二进制旁的 `.env` 需复制到明确指定的新路径，或用 `TERMPING_ENV_PATH` 指向原文件。
4. 对使用的每个来源先执行 `termping hooks preview --target <source>`，再执行 `termping hooks install --target <source>` 和 `termping hooks status --target <source>`。Hook 使用绝对可执行路径。原程序位于旧目录或移动便携目录后，应重新登记。Codex 等需要客户端信任确认的来源按宿主提示操作。Windows NSIS 安装完成后会自动执行 `termping hooks update`，只更新已有集成。单独更新 Claude 可执行 `termping hooks update --target claude`，旧版只有 `Stop` 的配置会自动补齐 `Notification`。更新会保留每个来源原有的 `--data-dir` 和 `--daemon-endpoint`，命令行显式传入的参数优先。DeepSeek 插件存放在数据目录内，使用自定义目录时需指定该目录才能发现插件。
5. 如需持久队列，执行 `termping daemon start` 和 `termping daemon health`。设置更新后用 `termping daemon reload-config` 刷新。用应用的「测试」按钮或实际客户端完整回合验证送达。

旧名称的 NSIS 安装版在 Windows 中有独立的安装记录。切换前退出旧版并关闭旧版的开机自启动，切换后可在新版中重新开启。

Windows NSIS 升级前会关闭安装目录中的 `termping-desktop.exe` 和 `termping.exe`，包括托盘和后台 Daemon。旧卸载程序没有声明能保留 Hook 时，安装包直接原地升级。支持保留 Hook 的版本也可以选择先卸载再安装。只有单独卸载时才会执行 `termping hooks uninstall`，清理本应用管理的 Hook，保留第三方命令。

批量更新或卸载遇到无法读取的配置时会继续处理其他来源，最后返回非零退出码。加上 `--json` 可以在 `failed` 中查看失败的来源及原因。若同一来源的多条 Hook 指向不同数据目录或 Daemon 地址，更新会保留原配置并报告冲突。确认所需参数后，可用 `hooks install --target <source>` 重新登记。

手动替换便携版或 CLI 文件前，先关闭桌面并停止 Daemon。检查 DB 队列状态并保留整个数据目录的停机快照，便于回退。CLI 与桌面打包版本应一起更新。回退时先停新进程，使用保存的旧可执行文件、配置和 Hook 快照。若已经存在新版本入队且未发送的事件，恢复更早的整个快照会丢掉这些事件，切换前先处理队列。

## 构建目标

```sh
cargo build --locked --release -p notify-cli -p notify-sources --bins
npm ci
npm run dist:windows
python tools/package-release.py artifacts/p7/release
```

Windows 的 NSIS 同次 Build 生成便携所需的两份二进制，打包器从该输出组装 ZIP。独立生成便携目录也可执行 `npm run dist:portable`。自定义模板 `src-tauri/windows/installer.nsi` 基于 tauri-bundler 2.8.1（tauri-cli 2.10.1）；升级 Tauri CLI 或 NSIS 工具链时需同步核对模板占位符，并回归托盘与 Daemon 运行中的升级/卸载流程。

在对应的 macOS 宿主上可执行 `npm run dist:mac -- --target x86_64-apple-darwin` 或 `--target aarch64-apple-darwin`。分发到其他用户前需完成代码签名与公证。在对应 Linux 宿主执行 `npm run dist:linux`，安装 WebKitGTK 4.1 和对应 runner 的托盘及本机打包依赖。Windows ARM64 仍需核对 Tauri、WebView2 与 NSIS 工具链，Linux ARM64 仍需验证 AppImage/deb。 [桌面构建工作流](../../.github/workflows/p6-desktop.yml) · [平台验证结果](../migration/P7-release-report.md)

## GitHub Actions 制品

推送 `main`、与构建有关的 PR 或手动运行 **Desktop and CLI builds**，可从对应运行的 **Artifacts** 下载以下三组制品。每组均包含 CLI/Daemon、桌面包、SHA-256 清单、两份 SBOM 和第三方许可。

| 目标 | 桌面包 | CLI/Daemon |
| --- | --- | --- |
| Windows x64 | NSIS 安装包、Portable ZIP | ZIP |
| macOS Apple Silicon | DMG | tar.gz |
| Linux x64 | AppImage、deb | tar.gz |

从 Actions 下载的 AppImage 如无执行权限，可使用 `chmod +x <package>.AppImage`。CLI 的 tar.gz 保留包内执行权限。 [GitHub Actions 制品权限](https://github.com/actions/upload-artifact#permission-loss)

准备发版时，先推送更新版本号的提交到 `main`。该提交的三平台构建通过后，为同一个提交推送与应用版本一致的 `v<version>` 标签。发布工作流会复用这次构建的制品，重新核对 SHA-256 并上传到同名 GitHub Release 草稿。三平台制品已就绪时，目标是打标签后 3 分钟内生成草稿。

如果对应的 `main` 构建仍在运行，标签工作流会等待它完成。找不到同一提交的完整、有效制品时，标签会执行完整构建。发版前在草稿中核对签名和 P7 待审事项，由维护者确认后发布。 [GitHub Actions](https://github.com/wenxingyu/TermPing/actions/workflows/p6-desktop.yml)
