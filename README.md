# TermPing

[简体中文](README_zh.md)

TermPing delivers completion, failure, and supported input-required notifications for AI coding tools. The Rust executable includes a standalone CLI and an optional single-user daemon. The desktop app uses Tauri and React. Packaged builds run without Node.js.

The integration supports Claude Code, Codex, Gemini CLI, OpenCode, ZCode, DeepSeek Harness, Grok CLI, Antigravity, and Herdr. Desktop file watching is off by default. Turn it on to follow Claude, Codex, and Gemini session files. The app remembers your choice across restarts and reinstalls that keep your settings. Desktop, sound, Webhook (Feishu/Lark, DingTalk, WeCom, and generic HTTP), Telegram, SMTP, and Gotify can be configured per source. AI summaries are optional.

## Quick start

Add the CLI package directory to your PATH, or run the executable beside the desktop app.

On Windows, launch `termping-desktop.exe` and use `termping.exe` in the terminal. Settings live under `%APPDATA%/termping` or `~/.termping`. Use `TERMPING_DATA_DIR` to override this directory and `TERMPING_ENV_PATH` to select an environment file. Before switching, remove old hooks using the previous installation. Install fresh hooks with TermPing. To retain settings, copy `settings.json` and `.env` into the new directory.

```sh
termping paths
termping env-status --create-example
termping hooks status
termping hooks preview --target codex
termping hooks install --target codex
```

After installing or updating, run codex in a terminal, enter /hooks, review and trust the four TermPing commands, then fully quit and restart Codex. UserPromptSubmit starts timing and Stop checks the duration threshold. PermissionRequest alerts you to approval requests. PreToolUse matches only question tools. Settings are saved in CODEX_HOME/hooks.json (default ~/.codex/hooks.json).

Set up a destination in Channels, choose a tool and threshold in Sources, then select Test notification in Overview. Leave credential fields blank to use .env. Credentials entered in the form are saved in plain text in settings.json.

Overview shows up to 500 deliveries from the last 24 hours. Select a row to see the title, message and channel results. Titles and messages may contain sensitive information and are saved in plain text in the local `daemon/history.sqlite3` by default. Turn off **Save notification content** in system settings to store only metadata for future deliveries. Each new record triggers cleanup of expired and excess rows.

Windows completion cards style Markdown headings, bold text, lists and code. Windows and Linux cards preview up to about 320 characters, subject to available screen space. With **Save notification content** enabled, open a completion in Overview to read its saved text with tables, quotes and code blocks. Links and images display as text without loading external resources.

For watching existing session files, use `termping watch --sources codex`. To enable persistent queuing, run `termping daemon start`. On Windows, the executable is `termping.exe`.

## Sounds and Linux desktop cards

In Chinese, choose one of six offline voices in **Notification channels → Sound**. Xiaohe is the default. Each voice covers completion alerts for all nine tools and confirmation requests for all except Herdr. Preview any of the 17 phrases, or adjust the shared voice lead-in for all tools and voices (260, 500 or 700 ms, default 500 ms) if your device clips the first consonant. The recordings include a closing chord and need no API key. English alerts, other events and playback fallback use system speech. See [audio credits](crates/notify-channels/sounds/README.md).

Custom WAV files take priority. Disable speech for a chime alone. Set `channels.sound.tone` to `glass` (default) or `drop`. In sound settings, Preview plays the selected chime and Play test simulates a Claude completion using the current settings. Neither sends notifications to other channels.

On Linux, built-in recordings and chimes use PulseAudio or the PipeWire PulseAudio service first. Custom WAVs and fallback playback use paplay, pw-play or aplay (full volume only). System speech uses spd-say.

On X11 or XWayland, TermPing uses a built-in Rust window to display a card with the same source icons, status colors and layout as Windows. Cards stay open by default. Adjust the timeout for each event in Advanced settings. With workspace focus enabled, hooks prefer the originating window ID, then match the launching process and project folder. File watchers use the folder in the window title. Click the card body or Return to workspace to activate the selected window. Tied candidates leave the button set to Dismiss. This does not select individual terminal tabs. Click × to dismiss without switching. Native Wayland windows may be inaccessible.

Linux cards embed [TermPing Sans](crates/notify-channels/fonts/README.md), a subset of Source Han Sans for common Simplified Chinese characters, English, numbers and punctuation. Characters outside the subset use installed system fonts.

Cards require no external utilities. On Debian or Ubuntu, optional packages include `pulseaudio-utils` for audio and `libnotify-bin` for fallback notifications. If the card cannot open, TermPing falls back to `notify-send` with a status icon. The desktop environment controls system notification behavior.

## Build and verify

```sh
cargo build --locked --release -p notify-cli -p notify-sources --bins
cargo test --locked --workspace
npm ci
npm run typecheck
npm run build:runtime -- --debug
cargo test --locked --manifest-path src-tauri/Cargo.toml
```

On a Windows x64 host, `npm run dist:windows` builds the NSIS installer. Other target commands, installation, upgrades, and Hook reinstallation are covered in the [installation guide](docs/installation/README.md). The [P7 release report](docs/migration/P7-release-report.md) records the verified Windows packages, unresolved compatibility items, and outstanding platform checks.

## Documentation

- [Architecture](docs/architecture/overview.md)
- [Performance and reproduction commands](docs/performance/README.md)
- [Migration and upstream compatibility](docs/migration/P7-compatibility-matrix.md)
- [Troubleshooting](docs/troubleshooting/README.md)

This ISC-licensed migration uses ZekerTop's AI CLI Complete Notify v2.20.0 as its compatibility baseline. [Upstream repository](https://github.com/ZekerTop/ai-cli-complete-notify) · [License](LICENSE)
