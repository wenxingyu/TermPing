use super::DesktopCard;
use notify_types::NotificationKind;

pub(crate) const WIDTH: i32 = 394;
pub(crate) const PAD: i32 = 16;
pub(crate) const RADIUS: i32 = 14;
pub(crate) const HEADER_DIVIDER: i32 = 64;
pub(crate) const GAP: i32 = 12;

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

pub(crate) fn duration(card: &DesktopCard) -> String {
    if card.duration.is_empty() {
        String::new()
    } else {
        let label = if card.english { "Duration" } else { "耗时" };
        format!("{label}  {}", card.duration)
    }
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
