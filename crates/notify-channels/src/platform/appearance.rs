use super::DesktopCard;
use notify_types::NotificationKind;

pub(crate) const WIDTH: i32 = 394;
pub(crate) const PAD: i32 = 16;
pub(crate) const RADIUS: i32 = 14;
pub(crate) const HEADER_DIVIDER: i32 = 64;
pub(crate) const GAP: i32 = 12;

// Allow eight 20px lines with 4px paragraph gaps for completion previews.
pub(crate) fn body_limit(kind: NotificationKind, task: bool) -> i32 {
    if kind == NotificationKind::Complete && !task {
        188
    } else {
        104
    }
}

pub(crate) fn icon_size(source: &str) -> i32 {
    if source == "claude" {
        24
    } else {
        28
    }
}

pub(crate) fn action(target: bool, english: bool) -> &'static str {
    match (target, english) {
        (true, true) => "Return to workspace",
        (true, false) => "返回工作区",
        (false, true) => "Dismiss",
        (false, false) => "知道了",
    }
}

pub(crate) fn footer(card: &DesktopCard, kind: NotificationKind, timestamp: u64) -> String {
    let mut text = String::new();
    if !card.duration.is_empty() {
        let label = if card.english { "Duration" } else { "耗时" };
        text = format!("{label}  {}", card.duration);
    }
    if kind == NotificationKind::Complete && timestamp != 0 {
        if let Some(time) = i64::try_from(timestamp)
            .ok()
            .and_then(chrono::DateTime::from_timestamp_millis)
        {
            let local = time.with_timezone(&chrono::Local);
            let clock = local.format("%H:%M");
            if !text.is_empty() {
                text.push_str(" · ");
            }
            if card.english {
                text.push_str(&format!("Done {clock}"));
            } else {
                text.push_str(&format!("{clock} 完成"));
            }
        }
    }
    text
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    pub(crate) status: u32,
    pub(crate) surface: u32,
    pub(crate) border: u32,
    pub(crate) text: u32,
    pub(crate) body: u32,
    pub(crate) muted: u32,
    pub(crate) tile: u32,
    pub(crate) action: u32,
    pub(crate) on_action: u32,
}

pub(crate) fn palette(dark: bool, kind: NotificationKind, convert: impl Fn(u32) -> u32) -> Palette {
    let colors = if dark {
        [
            0x111827, 0x2b3950, 0xedf3ff, 0xcbd5e1, 0xa5b4cd, 0x192f50, 0x60a5ff, 0x111827,
        ]
    } else {
        [
            0xffffff, 0xe1e8f2, 0x101b39, 0x37465e, 0x5c6e8d, 0xecf4ff, 0x126ff0, 0xffffff,
        ]
    };
    let [surface, border, text, body, muted, tile, action, on_action] = colors.map(&convert);
    let status: u32 = match (dark, kind) {
        (false, NotificationKind::Complete) => 0x05965c,
        (false, NotificationKind::Confirm) => 0xf68723,
        (false, NotificationKind::Error) => 0xd6314b,
        (true, NotificationKind::Complete) => 0x34d399,
        (true, NotificationKind::Confirm) => 0xffb252,
        (true, NotificationKind::Error) => 0xff8698,
    };
    Palette {
        status: convert(status),
        surface,
        border,
        text,
        body,
        muted,
        tile,
        action,
        on_action,
    }
}

pub(crate) fn png(source: &str) -> &'static [u8] {
    #[repr(align(4))]
    struct Png<const N: usize>([u8; N]);
    macro_rules! logo {
        ($path:literal) => {{
            const BYTES: &[u8; include_bytes!($path).len()] = include_bytes!($path);
            static PNG: Png<{ BYTES.len() }> = Png(*BYTES);
            &PNG.0[..]
        }};
    }
    match source {
        "claude" => logo!("../../../../src-ui/assets/sources/claude-color.png"),
        "herdr" => logo!("../../../../src-ui/assets/sources/herdr.png"),
        "codex" => logo!("../../../../src-ui/assets/sources/popup/codex.png"),
        "gemini" => logo!("../../../../src-ui/assets/sources/popup/gemini.png"),
        "opencode" => logo!("../../../../src-ui/assets/sources/popup/opencode.png"),
        "zcode" => logo!("../../../../src-ui/assets/sources/popup/zcode.png"),
        "deepseek" => logo!("../../../../src-ui/assets/sources/popup/deepseek.png"),
        "grok" => logo!("../../../../src-ui/assets/sources/popup/grok.png"),
        "antigravity" => logo!("../../../../src-ui/assets/sources/popup/antigravity.png"),
        _ => logo!("../../../../src-tauri/icons/32x32.png"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_uses_local_completion_event_time_only_for_completed_tasks() {
        let mut card = DesktopCard {
            styles: Vec::new(),
            heading: String::new(),
            context: String::new(),
            result: String::new(),
            prompt: String::new(),
            duration: "1m 9s".into(),
            english: false,
        };
        let event = chrono::Local::now();
        let ts = event.timestamp_millis() as u64;
        let clock = event.format("%H:%M");
        let complete = NotificationKind::Complete;
        assert_eq!(
            footer(&card, complete, ts),
            format!("耗时  1m 9s · {clock} 完成")
        );
        for kind in [NotificationKind::Confirm, NotificationKind::Error] {
            assert_eq!(footer(&card, kind, ts), "耗时  1m 9s");
        }
        for invalid in [0, u64::MAX] {
            assert_eq!(footer(&card, complete, invalid), "耗时  1m 9s");
        }
        card.duration.clear();
        assert_eq!(footer(&card, complete, ts), format!("{clock} 完成"));
        card.english = true;
        assert_eq!(footer(&card, complete, ts), format!("Done {clock}"));
    }
}
