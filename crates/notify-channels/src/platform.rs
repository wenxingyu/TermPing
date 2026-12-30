use super::{Outcome, Stage};
use notify_config::{Environment, Settings};
#[cfg(test)]
use notify_types::Origin;
use notify_types::{Notification, NotificationKind};
#[cfg(any(not(windows), test))]
use std::path::PathBuf;
use std::{path::Path, time::Duration};
#[cfg(not(windows))]
use std::{
    process::{Command, Stdio},
    time::Instant,
};

#[cfg(any(windows, target_os = "linux"))]
mod appearance;
mod card;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod x11_workspace;
pub(super) use card::desktop_titles;
pub(super) use card::DesktopCard;
#[cfg(target_os = "linux")]
pub use linux::{audio::run_linux_chime, run_linux_popup};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{run_windows_popup, sync_popup_theme};

pub(super) fn available(channel: &str, env: &Environment) -> bool {
    if cfg!(any(windows, target_os = "macos")) || wsl(env) {
        return true;
    }
    cfg!(target_os = "linux") && matches!(channel, "desktop" | "sound")
}

fn wsl(env: &Environment) -> bool {
    cfg!(target_os = "linux")
        && (env.first(&["WSL_INTEROP", "WSL_DISTRO_NAME"]).is_some()
            || std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .is_ok_and(|value| value.to_ascii_lowercase().contains("microsoft")))
}

#[derive(Clone, Copy)]
pub(super) enum Problem {
    Unavailable,
    Denied,
    Failed,
    Timeout,
}

impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "platform notification service is unavailable",
            Self::Denied => "system notifications are disabled or permission was denied",
            Self::Failed => "platform notification failed",
            Self::Timeout => "platform notification timeout",
        }
    }
    fn stage(self) -> Stage {
        match self {
            Self::Unavailable => Stage::NotSent,
            Self::Timeout => Stage::Unknown,
            _ => Stage::Rejected,
        }
    }
}

pub(super) fn send(
    channel: &'static str,
    settings: &Settings,
    env: &Environment,
    note: &Notification,
    bridge: bool,
) -> Outcome {
    let result = match channel {
        "desktop" => desktop(settings, env, note, bridge),
        "sound" => sound(settings, env, Some(note), None).map(|_| ()),
        _ => Err(Problem::Unavailable),
    };
    match result {
        Ok(()) => Outcome::from(channel, Stage::Sent, Ok(())),
        Err(error) => Outcome::failed(channel, error.stage(), error.message()),
    }
}

#[cfg(not(windows))]
fn run(command: &mut Command, timeout: Duration) -> Result<(), Problem> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Problem::Unavailable)?;
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(|_| Problem::Failed)? {
            return if status.success() {
                Ok(())
            } else if status.code() == Some(2) {
                Err(Problem::Denied)
            } else {
                Err(Problem::Failed)
            };
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Problem::Timeout);
        }
        std::thread::sleep(remaining.min(Duration::from_millis(20)));
    }
}

#[cfg(not(windows))]
fn ps_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''").replace('\0', ""))
}

#[cfg(not(windows))]
fn powershell(env: &Environment, script: &str) -> Command {
    let program = if wsl(env) {
        let installed =
            PathBuf::from("/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe");
        if installed.is_file() {
            installed
        } else {
            PathBuf::from("powershell.exe")
        }
    } else {
        PathBuf::from("powershell.exe")
    };
    let encoded = encoded_powershell_script(script);
    let mut command = Command::new(program);
    command.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded]);
    command
}

#[cfg(not(windows))]
fn encoded_powershell_script(script: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(
        script
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>(),
    )
}

fn desktop(
    settings: &Settings,
    env: &Environment,
    note: &Notification,
    bridge: bool,
) -> Result<(), Problem> {
    #[cfg(windows)]
    {
        let _ = bridge;
        let card = DesktopCard::for_popup(note, settings);
        let focus = windows::FocusRequest::from_settings(settings, env, note.cwd.as_deref());
        windows::persistent_popup(&card, note, settings, focus)
    }
    #[cfg(not(windows))]
    {
        let desktop = settings.desktop();
        let timeout = Duration::from_millis(
            desktop.balloon_ms.unwrap_or(3000.0).clamp(500.0, 12000.0) as u64,
        );
        let (title, body) = desktop_titles(settings, note);
        if cfg!(target_os = "macos") {
            if bridge && env.get("TERMPING_DESKTOP_STDOUT") == Some("1") {
                println!(
                    "__TERMPING_DESKTOP__{}",
                    serde_json::json!({"title":title,"body":body})
                );
                return Ok(());
            }
            return run(Command::new("/usr/bin/osascript").args(["-e",
                "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run",
                "--", &title, &body]), Duration::from_secs(5));
        }
        if wsl(env) {
            let xml = ps_literal(&toast_xml(&title, &body));
            let app = ps_literal(
                env.nonempty("DESKTOP_APP_USER_MODEL_ID")
                    .or(desktop.app_user_model_id.as_deref())
                    .unwrap_or("io.github.wenxingyu.termping"),
            );
            let script = format!(
                r#"
$ErrorActionPreference = 'Stop'
[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType=WindowsRuntime] | Out-Null
[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType=WindowsRuntime] | Out-Null
$doc = New-Object Windows.Data.Xml.Dom.XmlDocument
$doc.LoadXml({xml})
$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier({app})
if ($notifier.Setting -ne 'Enabled') {{ exit 2 }}
$toast = [Windows.UI.Notifications.ToastNotification]::new($doc)
$notifier.Show($toast)
"#
            );
            match run(&mut powershell(env, &script), Duration::from_secs(5)) {
                Ok(()) => return Ok(()),
                Err(Problem::Unavailable | Problem::Failed) => (),
                Err(error) => return Err(error),
            }
        }
        #[cfg(target_os = "linux")]
        if !wsl(env) && linux::popup(settings, env, note).is_ok() {
            return Ok(());
        }
        let icon = match note.kind {
            NotificationKind::Complete => "dialog-information",
            NotificationKind::Confirm => "dialog-question",
            NotificationKind::Error => "dialog-error",
        };
        let urgency = if note.kind == NotificationKind::Error {
            "critical"
        } else {
            "normal"
        };
        run(
            Command::new("notify-send").args([
                "--app-name=TermPing",
                &format!("--icon={icon}"),
                &format!("--urgency={urgency}"),
                &format!("--expire-time={}", timeout.as_millis()),
                "--",
                &title,
                &body,
            ]),
            Duration::from_secs(5),
        )
    }
}

#[cfg(any(not(windows), test))]
fn toast_xml(title: &str, body: &str) -> String {
    fn escape(text: &str) -> String {
        text.chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
            .collect::<String>()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
    format!("<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual><audio silent=\"true\"/></toast>", escape(title), escape(body))
}

#[derive(serde::Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SoundStatus {
    Played,
    Muted,
    SpeechFallback,
    SpeechOnly,
    CustomFailed,
    Timeout,
    Unavailable,
    Failed,
}

/// Test only the local sound channel, independent of delivery policy and history.
pub fn test_sound(settings: &Settings, env: &Environment, preview: Option<&str>) -> SoundStatus {
    let config = settings.sound();
    if preview.is_none() && config.use_custom && config.custom_path.is_none() {
        return SoundStatus::CustomFailed;
    }
    match sound(settings, env, None, preview) {
        Ok(status) => status,
        Err(Problem::Timeout) => SoundStatus::Timeout,
        Err(_) if preview.is_none() && config.use_custom => SoundStatus::CustomFailed,
        Err(Problem::Unavailable) => SoundStatus::Unavailable,
        Err(_) => SoundStatus::Failed,
    }
}

fn sound(
    settings: &Settings,
    env: &Environment,
    note: Option<&Notification>,
    preview: Option<&str>,
) -> Result<SoundStatus, Problem> {
    let sound = settings.sound();
    let volume = sound.volume.unwrap_or(100.0).clamp(0.0, 100.0) as u32;
    if volume == 0 {
        return Ok(SoundStatus::Muted);
    }
    if let Some(tone) = preview {
        return chime(env, Some(tone), volume, false).map(|_| SoundStatus::Played);
    }
    let fallback = sound.fallback_beep;
    let custom = sound
        .use_custom
        .then_some(sound.custom_path.as_deref())
        .flatten();
    let timeout = Duration::from_secs(12);
    if let Some(path) = custom {
        let result = play_file(env, Path::new(path), volume, timeout);
        if result.is_err() && fallback {
            let _ = chime(env, sound.tone.as_deref(), volume, fallback);
        }
        return result.map(|_| SoundStatus::Played);
    }
    if !sound.tts {
        return chime(env, sound.tone.as_deref(), volume, fallback).map(|_| SoundStatus::Played);
    }
    let english = settings.ui().english();
    // The settings test uses the same routing as a Claude completion.
    let (source, kind) = note
        .map(|n| (n.source.as_str(), n.kind))
        .unwrap_or(("claude", NotificationKind::Complete));
    if let Some(clip) = recorded_voice(source, kind, english) {
        // The recording already includes the ending chord. Only fall through
        // to system speech if the local audio player could not play the clip.
        if play_embedded(env, clip, volume).is_ok() {
            return Ok(SoundStatus::Played);
        }
    }
    let title = note.map(|n| n.task.title.as_str()).unwrap_or(if english {
        "Sound test"
    } else {
        "提示音测试"
    });
    let title: String = title.chars().take(200).collect();
    #[cfg(windows)]
    let result = windows::speak(&title, volume, timeout);
    #[cfg(not(windows))]
    let result = if cfg!(target_os = "macos") {
        run(Command::new("/usr/bin/say").args(["--", &title]), timeout)
    } else if wsl(env) {
        run(&mut powershell(env, &format!(
            "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Speech; $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; try {{ $voice.Volume = {volume}; $voice.Speak({}) }} finally {{ $voice.Dispose() }}", ps_literal(&title)
        )), timeout)
    } else {
        run(
            audio_tool("spd-say").args([
                "--wait",
                &format!("--volume={}", volume as i32 - 100),
                "--",
                &title,
            ]),
            Duration::from_secs(4),
        )
    };
    if result.is_err() && !fallback {
        return result.map(|_| SoundStatus::Played);
    }
    let tone = chime(env, sound.tone.as_deref(), volume, fallback);
    if cfg!(target_os = "linux") && !wsl(env) {
        return speech_result(result, tone);
    }
    result.map(|_| SoundStatus::Played)
}

fn speech_result(
    speech: Result<(), Problem>,
    tone: Result<(), Problem>,
) -> Result<SoundStatus, Problem> {
    match (speech, tone) {
        (Ok(()), Ok(())) => Ok(SoundStatus::Played),
        (Ok(()), Err(_)) => Ok(SoundStatus::SpeechOnly),
        (Err(_), Ok(())) => Ok(SoundStatus::SpeechFallback),
        (Err(_), Err(problem)) => Err(problem),
    }
}

#[cfg(not(windows))]
fn audio_tool(name: &str) -> Command {
    let mut cmd = Command::new(name);
    // System players need their own libraries, not AppImage's WebKit/GTK stack.
    if std::env::var_os("APPIMAGE").is_some() {
        cmd.env_remove("LD_LIBRARY_PATH")
            .env_remove("GIO_MODULE_DIR");
    }
    cmd
}

fn play_file(
    env: &Environment,
    path: &Path,
    volume: u32,
    timeout: Duration,
) -> Result<(), Problem> {
    #[cfg(windows)]
    {
        let _ = env;
        windows::play_file(path, volume, timeout)
    }
    #[cfg(not(windows))]
    {
        if cfg!(target_os = "macos") {
            return run(
                Command::new("/usr/bin/afplay")
                    .args(["-v", &format!("{:.2}", f64::from(volume) / 100.0)])
                    .arg(path),
                timeout,
            );
        }
        if wsl(env) {
            let path = ps_literal(&windows_path(&path.to_string_lossy()));
            let script = format!(
                r#"
$ErrorActionPreference = 'Stop'
$player = New-Object -ComObject WMPlayer.OCX
$player.URL = [IO.Path]::GetFullPath({path})
$player.settings.volume = {volume}
try {{
    $player.controls.play()
    $until = [DateTime]::UtcNow.AddSeconds(2)
    while ($player.playState -ne 3 -and [DateTime]::UtcNow -lt $until) {{ Start-Sleep -Milliseconds 20 }}
    if ($player.playState -ne 3) {{ throw 'Audio unavailable' }}
    while ($player.playState -eq 3) {{ Start-Sleep -Milliseconds 50 }}
}} finally {{ $player.close() }}
"#
            );
            return run(&mut powershell(env, &script), timeout);
        }
        let deadline = Instant::now() + timeout;
        let mut error = Problem::Unavailable;
        for tool in ["paplay", "pw-play", "aplay"] {
            let mut cmd = audio_tool(tool);
            match tool {
                "paplay" => cmd.arg(format!("--volume={}", u64::from(volume) * 65536 / 100)),
                "pw-play" => cmd.arg(format!("--volume={:.2}", f64::from(volume) / 100.0)),
                // aplay has no per-stream volume control.
                _ if volume < 100 => continue,
                _ => cmd.arg("-q"),
            };
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(Problem::Timeout);
            }
            match run(cmd.arg("--").arg(path), remaining) {
                Ok(()) => return Ok(()),
                Err(Problem::Unavailable) => (),
                Err(Problem::Timeout) => return Err(Problem::Timeout),
                Err(_) => error = Problem::Failed,
            }
        }
        Err(error)
    }
}

struct Recording {
    source: &'static str,
    kind: NotificationKind,
    name: &'static str,
    wav: &'static [u8],
}

macro_rules! recording {
    ($source:literal, $kind:ident, $suffix:literal) => {
        Recording {
            source: $source,
            kind: NotificationKind::$kind,
            name: concat!($source, $suffix),
            wav: include_bytes!(concat!("../sounds/", $source, $suffix, ".wav")),
        }
    };
}

// Routing and the Linux playback helper must agree on the available clips.
const RECORDINGS: &[Recording] = &[
    recording!("claude", Complete, "-done"),
    recording!("codex", Complete, "-done"),
    recording!("gemini", Complete, "-done"),
    recording!("opencode", Complete, "-done"),
    recording!("zcode", Complete, "-done"),
    recording!("deepseek", Complete, "-done"),
    recording!("grok", Complete, "-done"),
    recording!("antigravity", Complete, "-done"),
    recording!("herdr", Complete, "-done"),
    recording!("claude", Confirm, "-confirm"),
    recording!("codex", Confirm, "-confirm"),
];

fn recorded_voice(source: &str, kind: NotificationKind, english: bool) -> Option<&'static str> {
    if english {
        return None;
    }
    RECORDINGS
        .iter()
        .find(|clip| clip.source == source && clip.kind == kind)
        .map(|clip| clip.name)
}

fn embedded_wav(name: &str) -> Option<&'static [u8]> {
    match name {
        "glass" => Some(include_bytes!("../sounds/glass.wav")),
        "drop" => Some(include_bytes!("../sounds/drop.wav")),
        _ => RECORDINGS
            .iter()
            .find(|clip| clip.name == name)
            .map(|clip| clip.wav),
    }
}

fn chime(
    env: &Environment,
    tone: Option<&str>,
    volume: u32,
    fallback: bool,
) -> Result<(), Problem> {
    let name = if tone == Some("drop") {
        "drop"
    } else {
        "glass"
    };
    play_embedded(env, name, volume).or_else(|error| {
        if fallback {
            beep(env).map_err(|_| error)
        } else {
            Err(error)
        }
    })
}

fn play_embedded(env: &Environment, name: &str, volume: u32) -> Result<(), Problem> {
    use std::io::Write;
    let bytes = embedded_wav(name).ok_or(Problem::Unavailable)?;
    #[cfg(target_os = "linux")]
    if !wsl(env) && linux::audio::play(name, volume).is_ok() {
        return Ok(());
    }
    let mut builder = tempfile::Builder::new();
    builder.suffix(".wav");
    // WSL plays through the Windows media player, which needs a mounted drive.
    let mut file = if wsl(env) {
        builder.tempfile_in("/mnt/c/Windows/Temp")
    } else {
        builder.tempfile()
    }
    .map_err(|_| Problem::Failed)?;
    file.write_all(bytes).map_err(|_| Problem::Failed)?;
    let path = file.into_temp_path();
    play_file(env, &path, volume, Duration::from_secs(5))
}

fn beep(env: &Environment) -> Result<(), Problem> {
    #[cfg(windows)]
    {
        let _ = env;
        windows::beep()
    }
    #[cfg(not(windows))]
    {
        let timeout = Duration::from_secs(3);
        if cfg!(target_os = "macos") {
            run(
                Command::new("/usr/bin/osascript").args(["-e", "beep 1"]),
                timeout,
            )
        } else if wsl(env) {
            run(&mut powershell(env, "[Console]::Beep(800, 350)"), timeout)
        } else {
            run(
                audio_tool("canberra-gtk-play").args(["-i", "bell"]),
                timeout,
            )
        }
    }
}

#[cfg(not(windows))]
fn windows_path(path: &str) -> String {
    if let Some((drive, rest)) = path.strip_prefix("/mnt/").and_then(|p| p.split_once('/')) {
        if drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic() {
            return format!(
                "{}:\\{}",
                drive.to_ascii_uppercase(),
                rest.replace('/', "\\")
            );
        }
    }
    path.to_owned()
}

pub(super) fn card_theme(cfg: &Settings, env: &Environment) -> &'static str {
    let ui = cfg.ui();
    if let Some(configured) = env.nonempty("FEISHU_CARD_THEME").or(ui.theme_card()) {
        if configured.eq_ignore_ascii_case("dark") {
            return "dark";
        }
        if configured.eq_ignore_ascii_case("light") {
            return "light";
        }
    }
    #[cfg(windows)]
    if windows::dark_theme() {
        return "dark";
    }
    if env
        .nonempty("GTK_THEME")
        .is_some_and(|theme| theme.to_ascii_lowercase().contains("dark"))
    {
        return "dark";
    }
    "light"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_linux_speech_and_chime_independently() {
        assert!(matches!(
            speech_result(Err(Problem::Timeout), Ok(())),
            Ok(SoundStatus::SpeechFallback)
        ));
        assert!(matches!(
            speech_result(Ok(()), Err(Problem::Failed)),
            Ok(SoundStatus::SpeechOnly)
        ));
        assert!(matches!(
            speech_result(Err(Problem::Unavailable), Err(Problem::Timeout)),
            Err(Problem::Timeout)
        ));
    }

    #[test]
    fn chinese_recordings_match_the_source_and_event() {
        use NotificationKind::{Complete, Confirm, Error};
        let mut chord = None;
        for (source, kind, name) in [
            ("claude", Complete, "claude-done"),
            ("codex", Complete, "codex-done"),
            ("gemini", Complete, "gemini-done"),
            ("opencode", Complete, "opencode-done"),
            ("zcode", Complete, "zcode-done"),
            ("deepseek", Complete, "deepseek-done"),
            ("grok", Complete, "grok-done"),
            ("antigravity", Complete, "antigravity-done"),
            ("herdr", Complete, "herdr-done"),
            ("claude", Confirm, "claude-confirm"),
            ("codex", Confirm, "codex-confirm"),
        ] {
            assert_eq!(recorded_voice(source, kind, false), Some(name));
            assert_eq!(recorded_voice(source, kind, true), None);
            let wav = embedded_wav(name).unwrap();
            // Preserve the 260 ms startup buffer and the same pre-mixed chord.
            let pcm = &wav[44..];
            assert!(pcm[..260 * 48].iter().all(|&byte| byte == 0));
            let tail = &pcm[pcm.len() - 720 * 48..];
            assert!(tail.iter().any(|&byte| byte != 0));
            assert_eq!(*chord.get_or_insert(tail), tail);
        }
        for (source, kind) in [
            ("claude", Error),
            ("codex", Error),
            ("gemini", Confirm),
            ("other", Complete),
            ("other", Confirm),
        ] {
            assert_eq!(recorded_voice(source, kind, false), None);
        }
        assert!(embedded_wav("unknown").is_none());
    }

    #[test]
    fn embedded_sounds_match_native_linux_format() {
        for name in ["glass", "drop"]
            .into_iter()
            .chain(RECORDINGS.iter().map(|clip| clip.name))
        {
            let wav = embedded_wav(name).unwrap();
            assert_eq!(&wav[8..24], b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            assert_eq!(&wav[24..28], &24000u32.to_le_bytes());
            assert_eq!(&wav[34..40], b"\x10\0data");
            assert_eq!(&wav[40..44], &((wav.len() - 44) as u32).to_le_bytes());
        }
    }

    #[test]
    fn toast_xml_escapes_user_content_and_keeps_desktop_sound_independent() {
        let xml = toast_xml("<project> & task", "message \0 <ready>");
        assert!(xml.contains("&lt;project&gt; &amp; task"));
        assert!(xml.contains("message  &lt;ready&gt;"));
        assert!(!xml.contains('\0'));
        assert!(xml.contains("silent=\"true\""));
    }

    #[test]
    fn popup_card_preserves_cli_content_and_shows_codex_status() {
        use notify_types::Task;
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let env = Environment::default();
        let paths = notify_config::Paths::resolve(
            root.into(),
            root.join("termping.exe"),
            root.into(),
            &env,
            false,
        );
        let settings = Settings::save_patch(
            &paths,
            &env,
            Some(serde_json::json!({"ui": {"language": "en"}})),
        )
        .unwrap();
        let mut note = Notification {
            event_id: "test".into(),
            source: "codex".into(),
            session_id: "desktop-test".into(),
            x11_origin: None,
            session_title: String::new(),
            turn_id: None,
            cwd: Some(PathBuf::from("project")),
            origin: Origin::Cli,
            timestamp: 0,
            kind: NotificationKind::Complete,
            task: Task {
                title: "Test the delivery channel".into(),
                duration_ms: Some(600_000),
                ..Task::default()
            },
        };
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Test the delivery channel");
        assert_eq!(card.context, "Codex");
        assert_eq!(card.duration, "10m 0s");

        note.origin = Origin::Watch;
        note.task.user_text = "Check the installer".into();
        note.session_title = "Check the installer".into();
        note.task.output = "**First line**\n\n- Second line".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Check the installer");
        assert_eq!(card.context, "project");
        assert_eq!(card.result, "First line\nSecond line");
        assert!(card.prompt.is_empty());
        note.task.user_text.clear();
        note.session_title.clear();
        note.kind = NotificationKind::Error;
        note.task.output = "**Something went wrong**".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Codex failed");
        assert_eq!(card.context, "project");
        assert_eq!(card.result, "Something went wrong");

        note.kind = NotificationKind::Confirm;
        note.task.output = "Apply the change?".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Codex needs confirmation");
        assert_eq!(card.result, "Apply the change?");
    }

    #[test]
    fn popup_card_prefers_session_title_for_completion_and_status_for_alerts() {
        use notify_types::Task;
        let home = tempfile::tempdir().unwrap();
        let root = home.path();
        let env = Environment::default();
        let paths = notify_config::Paths::resolve(
            root.into(),
            root.join("termping.exe"),
            root.into(),
            &env,
            false,
        );
        let settings = Settings::save_patch(
            &paths,
            &env,
            Some(serde_json::json!({"ui": {"language": "zh-CN"}})),
        )
        .unwrap();
        let mut note = Notification {
            event_id: "test".into(),
            source: "claude".into(),
            session_id: "desktop-test".into(),
            x11_origin: None,
            session_title: "Session 标题显示与提示信息".into(),
            turn_id: None,
            cwd: Some(PathBuf::from("C:/Code/termping")),
            origin: Origin::Watch,
            timestamp: 0,
            kind: NotificationKind::Complete,
            task: Task {
                title: "Claude 完成".into(),
                output: "**已修复登录超时。**".into(),
                user_text: "优化提示信息".into(),
                duration_ms: Some(60_000),
                ..Task::default()
            },
        };
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Session 标题显示与提示信息");
        assert_eq!(card.context, "termping");
        assert_eq!(card.result, "已修复登录超时。");
        assert_eq!(card.prompt, "");
        assert_eq!(card.duration, "1m 0s");

        note.kind = NotificationKind::Error;
        note.task.title = "Claude 失败: boom".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 失败");
        assert_eq!(
            card.context,
            "termping · 优化提示信息 · Session 标题显示与提示信息"
        );

        note.session_title = "优化提示信息".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 失败");
        assert_eq!(card.context, "termping · 优化提示信息");

        note.session_title.clear();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 失败");
        assert_eq!(card.context, "termping · 优化提示信息");

        note.task.user_text.clear();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 失败");
        assert_eq!(card.context, "termping");

        note.session_title = "Session 标题显示与提示信息".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 失败");
        assert_eq!(card.context, "termping · Session 标题显示与提示信息");

        note.kind = NotificationKind::Confirm;
        note.task.user_text = "优化提示信息".into();
        note.task.output = "Claude needs your permission to use Bash".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 需要确认");
        assert_eq!(
            card.context,
            "termping · 优化提示信息 · Session 标题显示与提示信息"
        );
        assert_eq!(card.result, "请求使用 Bash，请回到工作区确认是否允许。");
        assert_eq!(card.prompt, "");

        note.task.user_text = "超长标题".repeat(100);
        note.task.output = "Claude needs your permission to run git status".into();
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Claude 需要确认");
        assert_eq!(card.result, note.task.output);
        note.kind = NotificationKind::Complete;
        note.task.output = "👋".repeat(200);
        let card = DesktopCard::for_popup(&note, &settings);
        assert_eq!(card.heading, "Session 标题显示与提示信息");
        assert_eq!(card.context, "termping");
        note.session_title.clear();
        note.cwd = None;
        let card = DesktopCard::for_popup(&note, &settings);
        assert!(card.heading.ends_with('…'));
        assert!(card.context.is_empty());
        assert!(card.result.encode_utf16().count() <= 120);
    }
}
