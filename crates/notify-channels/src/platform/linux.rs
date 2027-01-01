use super::{
    appearance,
    x11_workspace::{same_display, Workspace},
    DesktopCard, Environment, Notification, NotificationKind, Problem, Settings,
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, ExitCode, Stdio},
    time::Duration,
};

pub(crate) mod audio;
mod display;
mod surface;
mod window;

const MODE: &str = "--internal-desktop-popup";
const READY: u8 = 1;
type ResultBox<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
struct Notice {
    card: DesktopCard,
    source: String,
    kind: NotificationKind,
    #[serde(default)]
    timestamp: u64,
    dark: bool,
    seconds: u64,
    workspace: Option<Workspace>,
}

fn window_id(value: &str) -> Option<u32> {
    if let Some(hex) = value.strip_prefix("0x") {
        u32::from_str_radix(hex, 16).ok()
    } else {
        value.parse().ok()
    }
}

pub(super) fn popup(
    settings: &Settings,
    env: &Environment,
    note: &Notification,
) -> Result<(), Problem> {
    let display = env.nonempty("DISPLAY").ok_or(Problem::Unavailable)?;
    let ui = settings.ui();
    let desktop = settings.desktop();
    let seconds = match note.kind {
        NotificationKind::Complete => desktop.complete_seconds,
        NotificationKind::Confirm => desktop.confirm_seconds,
        NotificationKind::Error => desktop.error_seconds,
    };
    let theme = &settings.value()["ui"];
    let dark = match theme["desktopTheme"]
        .as_str()
        .or_else(|| theme["theme"].as_str())
    {
        Some("dark") => true,
        Some("light") => false,
        _ => env
            .nonempty("GTK_THEME")
            .is_some_and(|s| s.to_ascii_lowercase().contains("dark")),
    };
    // The daemon's own WINDOWID may belong to an unrelated launcher.
    let origin = note.x11_origin.as_ref();
    let local = origin.is_none_or(|hint| same_display(&hint.display, display));
    let workspace = (ui.auto_focus_on_notify && local).then(|| Workspace {
        target: ui.focus_target,
        folder: note
            .cwd
            .as_deref()
            .and_then(std::path::Path::file_name)
            .map(|s| s.to_string_lossy().into_owned()),
        window: match note.origin {
            notify_types::Origin::Cli => env.nonempty("WINDOWID").and_then(window_id),
            _ => origin.and_then(|hint| hint.window),
        },
        ancestors: origin
            .map(|hint| hint.ancestors.clone())
            .unwrap_or_default(),
    });
    launch(&Notice {
        card: DesktopCard::for_popup(note, settings),
        source: note.source.clone(),
        kind: note.kind,
        timestamp: note.timestamp,
        dark,
        seconds,
        workspace,
    })
    .map_err(|_| Problem::Unavailable)
}

// Use a private socket for the card and the map acknowledgement. The caller
// can exit immediately after the popup is visible, even with no expiry.
fn launch(notice: &Notice) -> ResultBox<()> {
    let (mut parent, child) = UnixStream::pair()?;
    let timeout = Some(Duration::from_secs(4));
    parent.set_read_timeout(timeout)?;
    parent.set_write_timeout(timeout)?;
    let mut process = Command::new(std::env::current_exe()?)
        .arg(MODE)
        .current_dir("/")
        .stdin(OwnedFd::from(child.try_clone()?))
        .stdout(OwnedFd::from(child))
        .stderr(Stdio::null())
        .spawn()?;
    let mut ready = || -> ResultBox<()> {
        serde_json::to_writer(&mut parent, notice)?;
        parent.shutdown(Shutdown::Write)?;
        let mut ack = [0];
        parent.read_exact(&mut ack)?;
        if ack != [READY] {
            return Err("invalid popup acknowledgement".into());
        }
        Ok(())
    };
    if let Err(error) = ready() {
        let _ = process.kill();
        let _ = process.wait();
        return Err(error);
    }
    // A long-lived daemon must reap dismissed cards.
    std::thread::spawn(move || {
        let _ = process.wait();
    });
    Ok(())
}

pub fn run_linux_popup() -> Option<ExitCode> {
    if std::env::args_os().nth(1).as_deref() != Some(MODE.as_ref()) {
        return None;
    }
    let run = || -> ResultBox<()> {
        let notice: Notice = serde_json::from_reader(io::stdin().lock().take(1024 * 1024))?;
        rustix::process::setsid()?;
        window::show(notice, || {
            let mut out = io::stdout().lock();
            out.write_all(&[READY])?;
            out.flush()
        })
    };
    Some(if run().is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_decimal_and_hex_window_ids() {
        assert_eq!(window_id("42"), Some(42));
        assert_eq!(window_id("0x2a"), Some(42));
        assert_eq!(window_id("invalid"), None);
    }

    #[test]
    fn card_buttons_follow_focus_setting_and_stay_inside_image() {
        let mut notice = Notice {
            card: DesktopCard {
                styles: Vec::new(),
                heading: "Build complete".into(),
                context: "demo".into(),
                prompt: String::new(),
                result: "Checks passed".into(),
                duration: "1m 20s".into(),
                english: true,
            },
            dark: false,
            source: "codex".into(),
            kind: NotificationKind::Complete,
            timestamp: 1_700_000_000_000,
            seconds: 0,
            workspace: None,
        };
        // A long completion and task together exceed the old 400px canvas.
        notice.card.result = "Result line\n".repeat(12);
        notice.card.prompt = "Task line\n".repeat(8);
        let tall = surface::draw(&notice, 96, (1920, 1080), false).unwrap();
        assert!(tall.height > 400);
        assert_eq!(
            tall.pixels.len(),
            usize::from(tall.width) * usize::from(tall.height) * 4
        );
        notice.card.result = "Checks passed".into();
        notice.card.prompt.clear();
        for focus in [false, true] {
            notice.workspace = focus.then_some(Workspace {
                target: None,
                folder: None,
                window: None,
                ancestors: vec![],
            });
            for dpi in [96, 144, 192] {
                let image = surface::draw(&notice, dpi, (1920, 1080), focus).unwrap();
                let px = |n: i32| ((n * dpi + 48) / 96) as i16;
                assert_eq!(image.width, px(394) as u16);
                if dpi == 96 {
                    assert_eq!(image.height, 160);
                    let pixel = |x: usize, y: usize| {
                        let pos = (y * usize::from(image.width) + x) * 4;
                        &image.pixels[pos..pos + 3]
                    };
                    assert_eq!(pixel(53, 49), &[0x5c, 0x96, 0x05]); // completion badge
                    assert_eq!(pixel(16, 64), &[0xf2, 0xe8, 0xe1]); // header divider
                    assert_eq!(pixel(16, 106), &[0xf2, 0xe8, 0xe1]); // footer divider
                    assert_eq!(
                        image.pressed(364, 24).unwrap().geometry(),
                        (350, 10, 28, 28)
                    );
                    let (x, y, w, h) = image.pressed(350, 131).unwrap().geometry();
                    assert_eq!((x + w as i16, y, h), (378, 116, 30));
                }
                assert_eq!(
                    image.pixels.len(),
                    usize::from(image.width) * usize::from(image.height) * 4
                );
                assert_eq!(image.hit(px(364), px(24)), Some(surface::Action::Close));
                let button = if focus {
                    surface::Action::Activate
                } else {
                    surface::Action::Close
                };
                assert_eq!(
                    image.hit(px(350), image.height as i16 - px(29)),
                    Some(button)
                );
                assert_eq!(
                    image.hit(px(100), px(25)),
                    focus.then_some(surface::Action::Activate)
                );
                assert_eq!(image.hit(px(400), px(25)), None);
            }
        }
    }
}
