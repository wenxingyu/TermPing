use super::{wide, DesktopCard};
use notify_types::{ConfirmationWatch, NotificationKind};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, io, process::ExitCode, ptr::null_mut};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            HiDpi::{
                GetDpiForSystem, SetThreadDpiAwarenessContext,
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            },
            Input::KeyboardAndMouse::VK_ESCAPE,
            WindowsAndMessaging::*,
        },
    },
};

mod host;
mod resolution;
mod surface;
pub(super) use host::forward;
pub use host::sync_popup_theme;
pub(super) const MODE: &str = "--internal-desktop-popup";
pub(super) const PROTOCOL: u8 = 2;
const CLASS: *const u16 = w!("TermPing Desktop Card");
const CLOSE: u16 = 100;
const ACTION: u16 = 101;
const LINE: u32 = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
const WRAP: u32 = DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_EXTERNALLEADING;

#[derive(Deserialize, Serialize)]
pub(super) struct Notice<C> {
    pub protocol: u8,
    pub card: C,
    pub source: String,
    pub dark: bool,
    #[serde(default)]
    pub follow_system: bool,
    pub target: Option<Workspace>,
    #[serde(default = "default_kind")]
    pub kind: NotificationKind,
    #[serde(default)]
    pub seconds: u64,
    #[serde(default)]
    pub confirmation: Option<ConfirmationWatch>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub timestamp: u64,
}

fn default_kind() -> NotificationKind {
    NotificationKind::Complete
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Workspace {
    pub handle: isize,
    pub pid: u32,
    pub maximize: bool,
}

impl Workspace {
    fn activate(&self) {
        let hwnd = self.handle as HWND;
        let mut pid = 0;
        unsafe {
            if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != self.pid {
                return;
            }
            if self.maximize {
                ShowWindowAsync(hwnd, SW_MAXIMIZE);
            } else if IsIconic(hwnd) != 0 {
                ShowWindowAsync(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
    }
}

/// Dispatch before the desktop single-instance check or the CLI argument parser.
pub fn run_windows_popup() -> Option<ExitCode> {
    if std::env::args_os().nth(1).as_deref() != Some(MODE.as_ref()) {
        return None;
    }
    let parsed: Result<Notice<DesktopCard>, _> = serde_json::from_reader(io::stdin().lock());
    Some(match parsed {
        Ok(notice) if notice.protocol == PROTOCOL => match host::run(notice) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        _ => ExitCode::FAILURE,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Palette {
    status: COLORREF,
    surface: COLORREF,
    border: COLORREF,
    text: COLORREF,
    muted: COLORREF,
    tile: COLORREF,
    action: COLORREF,
    on_action: COLORREF,
}

impl Palette {
    unsafe fn new(dark: bool, kind: NotificationKind) -> Self {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        ) != 0
            && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
        {
            return Self {
                status: GetSysColor(COLOR_HIGHLIGHT),
                surface: GetSysColor(COLOR_WINDOW),
                border: GetSysColor(COLOR_WINDOWTEXT),
                text: GetSysColor(COLOR_WINDOWTEXT),
                muted: GetSysColor(COLOR_WINDOWTEXT),
                tile: GetSysColor(COLOR_BTNFACE),
                action: GetSysColor(COLOR_HIGHLIGHT),
                on_action: GetSysColor(COLOR_HIGHLIGHTTEXT),
            };
        }
        let colors = if dark {
            [
                0x111827, 0x2b3950, 0xedf3ff, 0xa5b4cd, 0x192f50, 0x60a5ff, 0x111827,
            ]
        } else {
            [
                0xffffff, 0xe1e8f2, 0x101b39, 0x5c6e8d, 0xecf4ff, 0x126ff0, 0xffffff,
            ]
        };
        let [surface, border, text, muted, tile, action, on_action] =
            colors.map(|rgb: u32| rgb.swap_bytes() >> 8);
        let status: u32 = match (dark, kind) {
            (false, NotificationKind::Complete) => 0x05965c,
            (false, NotificationKind::Confirm) => 0xf68723,
            (false, NotificationKind::Error) => 0xd6314b,
            (true, NotificationKind::Complete) => 0x34d399,
            (true, NotificationKind::Confirm) => 0xffb252,
            (true, NotificationKind::Error) => 0xff8698,
        };
        Self {
            status: status.swap_bytes() >> 8,
            surface,
            border,
            text,
            muted,
            tile,
            action,
            on_action,
        }
    }
}

struct Font(HFONT);

impl Font {
    unsafe fn new(px: i32, weight: u32, english: bool) -> Self {
        Self(CreateFontW(
            -px,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            if english {
                w!("Segoe UI")
            } else {
                w!("Microsoft YaHei UI")
            },
        ))
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DeleteObject(self.0) };
        }
    }
}

struct Icon(HICON);

impl Icon {
    fn png(source: &str) -> &'static [u8] {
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
            "claude" => logo!("../../../../../src-ui/assets/sources/claude-color.png"),
            "herdr" => logo!("../../../../../src-ui/assets/sources/herdr.png"),
            "codex" => logo!("../../../../../src-ui/assets/sources/popup/codex.png"),
            "gemini" => logo!("../../../../../src-ui/assets/sources/popup/gemini.png"),
            "opencode" => logo!("../../../../../src-ui/assets/sources/popup/opencode.png"),
            "zcode" => logo!("../../../../../src-ui/assets/sources/popup/zcode.png"),
            "deepseek" => logo!("../../../../../src-ui/assets/sources/popup/deepseek.png"),
            "grok" => logo!("../../../../../src-ui/assets/sources/popup/grok.png"),
            "antigravity" => logo!("../../../../../src-ui/assets/sources/popup/antigravity.png"),
            _ => logo!("../../../../../src-tauri/icons/32x32.png"),
        }
    }

    unsafe fn new(source: &str, px: i32) -> Self {
        let bytes = Self::png(source);
        Self(CreateIconFromResourceEx(
            bytes.as_ptr(),
            bytes.len() as u32,
            1,
            0x0003_0000,
            px,
            px,
            0,
        ))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { DestroyIcon(self.0) };
        }
    }
}

#[test]
fn source_icons_are_distinct_and_load_as_native_windows_icons() {
    let fallback = Icon::png("unknown");
    let mut seen = std::collections::HashSet::new();
    for source in [
        "claude",
        "codex",
        "gemini",
        "opencode",
        "zcode",
        "deepseek",
        "grok",
        "antigravity",
        "herdr",
    ] {
        let png = Icon::png(source);
        assert!(
            png != fallback && seen.insert(png),
            "{source} must have its own icon"
        );
        for size in [24, 28, 42, 56] {
            let icon = unsafe { Icon::new(source, size) };
            assert!(!icon.0.is_null(), "{source} at {size}px");
        }
    }
    assert!(
        Icon::png("codex")
            == include_bytes!("../../../../../src-ui/assets/sources/popup/codex.png")
    );
}

struct Text {
    value: Vec<u16>,
    bounds: RECT,
    flags: u32,
    font: HFONT,
}

impl Text {
    fn new(value: &str, bounds: RECT, flags: u32, font: &Font) -> Self {
        Self {
            value: value.encode_utf16().collect(),
            bounds,
            flags: flags | DT_NOPREFIX,
            font: font.0,
        }
    }

    unsafe fn draw(&self, dc: HDC, flags: u32, color: COLORREF) -> i32 {
        // Win32 may inspect the string even when the supplied length is zero.
        if self.value.is_empty() {
            return 0;
        }
        let mut bounds = self.bounds;
        let old = SelectObject(dc, self.font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        let height = DrawTextW(
            dc,
            self.value.as_ptr(),
            self.value.len() as i32,
            &mut bounds,
            self.flags | flags,
        );
        SelectObject(dc, old);
        height
    }

    unsafe fn measure(&self, dc: HDC) -> i32 {
        if self.value.is_empty() {
            return 0;
        }
        let mut bounds = self.bounds;
        let old = SelectObject(dc, self.font);
        DrawTextW(
            dc,
            self.value.as_ptr(),
            self.value.len() as i32,
            &mut bounds,
            (self.flags & !DT_END_ELLIPSIS) | DT_CALCRECT,
        );
        SelectObject(dc, old);
        bounds.right - bounds.left
    }
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

struct CardWindow {
    title: Vec<u16>,
    target: Option<Workspace>,
    closed: Cell<bool>,
    pending_dpi: Cell<Option<i32>>,
    action: &'static str,
    close: &'static str,
    dpi: i32,
    bounds: RECT,
    close_bounds: RECT,
    action_bounds: RECT,
    divider: i32,
    icon: Icon,
    icon_size: i32,
    palette: Cell<Palette>,
    kind: NotificationKind,
    theme: Cell<Option<bool>>,
    text: Vec<Text>,
    painted: Cell<bool>,
    // Each Text stores the handle of one of these fonts.
    _fonts: [Font; 4],
}

impl CardWindow {
    unsafe fn new(notice: &Notice<DesktopCard>, area: RECT, dpi: i32) -> io::Result<Self> {
        let px = |dip| scale(dip, dpi);
        let card = &notice.card;
        let theme = (!notice.follow_system).then_some(notice.dark);
        let palette = Palette::new(theme.unwrap_or_else(super::dark_theme), notice.kind);
        let [heading, body, small, button] = [
            Font::new(px(15), FW_SEMIBOLD, card.english),
            Font::new(px(14), FW_NORMAL, card.english),
            Font::new(px(12), FW_NORMAL, card.english),
            Font::new(px(12), FW_SEMIBOLD, card.english),
        ];
        if [heading.0, body.0, small.0, button.0]
            .iter()
            .any(|font| font.is_null())
        {
            return Err(io::Error::other("could not create notification fonts"));
        }
        let width = px(394).min(area.right - area.left - px(24));
        let available_height = area.bottom - area.top - px(24);
        if width < px(220) || available_height < px(120) {
            return Err(io::Error::other("work area is too small"));
        }
        let pad = px(16);
        let right = width - pad;
        let close_bounds = rect(right - px(28), px(10), right, px(38));
        let heading_left = pad + px(50);
        let heading_top = if card.context.is_empty() {
            px(23)
        } else {
            px(13)
        };
        let text_right = close_bounds.left - px(8);
        let mut text = vec![Text::new(
            &card.heading,
            rect(heading_left, heading_top, text_right, heading_top + px(22)),
            LINE,
            &heading,
        )];
        if !card.context.is_empty() {
            text.push(Text::new(
                &card.context,
                rect(heading_left, px(35), text_right, px(53)),
                LINE,
                &small,
            ));
        }

        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        surface::set_scale(dc, dpi);
        let mut bottom = px(56);
        for (value, is_task, font) in [(&card.result, false, &body), (&card.prompt, true, &small)] {
            if value.is_empty() {
                continue;
            }
            let top = bottom + px(10);
            let max_height = (available_height - top - px(66)).clamp(0, px(104));
            if max_height < px(18) {
                break;
            }
            let left = if is_task {
                let label = if card.english { "Task" } else { "任务" };
                let left = pad + px(32);
                text.push(Text::new(
                    label,
                    rect(pad, top, left, top + px(18)),
                    LINE,
                    font,
                ));
                left
            } else {
                pad
            };
            // Lay out each paragraph independently. DrawText otherwise merges
            // the remaining newlines into the last visible row when clipped.
            let limit = top + max_height;
            let gap = px(4);
            let line_height = Text::new("Ag", rect(left, top, right, limit), WRAP, font)
                .draw(dc, DT_CALCRECT, 0)
                .max(1);
            let mut start = top;
            let mut lines = value.lines().peekable();
            while let Some(line) = lines.next() {
                let mut section = Text::new(line, rect(left, start, right, limit), WRAP, font);
                let available = limit - start;
                let height = section.draw(dc, DT_CALCRECT, 0).max(line_height);
                let last = height + gap + line_height > available;
                if last && lines.peek().is_some() && height <= available {
                    section.value.push('…' as u16);
                }
                bottom = start + height.min(available);
                section.bounds.bottom = bottom;
                text.push(section);
                if last {
                    break;
                }
                start = bottom + gap;
            }
        }

        let action = match (notice.target.is_some(), card.english) {
            (true, true) => "Return to workspace",
            (true, false) => "返回工作区",
            (false, true) => "Dismiss",
            (false, false) => "知道了",
        };
        let close = if card.english {
            "Close notification"
        } else {
            "关闭通知"
        };
        let duration = if card.duration.is_empty() {
            String::new()
        } else {
            let label = if card.english { "Duration" } else { "耗时" };
            format!("{label}  {}", card.duration)
        };
        let divider = bottom + px(12);
        let footer = divider + px(10);
        let action_height = px(30);
        let label = Text::new(action, rect(0, 0, 0, 0), LINE, &button);
        let scaled_width = label.measure(dc);
        // Keep enough room for native control metrics as well as the composited label.
        SetMapMode(dc, MM_TEXT);
        let label_width = scaled_width.max(label.measure(dc));
        let button_width = (label_width + px(28)).max(px(64));
        let action_bounds = rect(right - button_width, footer, right, footer + action_height);
        text.push(Text::new(
            &duration,
            rect(
                pad,
                footer,
                action_bounds.left - px(8),
                action_bounds.bottom,
            ),
            LINE,
            &small,
        ));
        DeleteDC(dc);
        let icon_size = px(if notice.source == "claude" { 24 } else { 28 });
        Ok(Self {
            title: wide(&card.title()),
            target: notice.target.clone(),
            closed: Cell::new(false),
            pending_dpi: Cell::new(None),
            action,
            close,
            dpi,
            bounds: rect(0, 0, width, action_bounds.bottom + px(14)),
            close_bounds,
            action_bounds,
            divider,
            icon: Icon::new(&notice.source, icon_size * surface::samples(dpi)),
            icon_size,
            palette: Cell::new(palette),
            theme: Cell::new(theme),
            kind: notice.kind,
            text,
            painted: Cell::new(false),
            _fonts: [heading, body, small, button],
        })
    }

    // Repaint in place so changing themes preserves focus, queue order and expiry.
    unsafe fn retheme(&self, hwnd: HWND, theme: Option<bool>) {
        self.theme.set(theme);
        let next = Palette::new(theme.unwrap_or_else(super::dark_theme), self.kind);
        if self.palette.replace(next) != next {
            RedrawWindow(
                hwnd,
                std::ptr::null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
    }

    unsafe fn draw(&self, dc: HDC, hwnd: HWND) {
        let palette = self.palette.get();
        let px = |dip| scale(dip, self.dpi);
        let pad = px(16);
        let stroke = px(1);
        rounded(dc, self.bounds, 0, palette.border);
        rounded(
            dc,
            rect(
                stroke,
                stroke,
                self.bounds.right - stroke,
                self.bounds.bottom - stroke,
            ),
            0,
            palette.surface,
        );
        rounded(
            dc,
            rect(pad, px(14), pad + px(40), px(54)),
            px(20),
            palette.tile,
        );
        if !self.icon.0.is_null() {
            let offset = (px(40) - self.icon_size) / 2;
            DrawIconEx(
                dc,
                pad + offset,
                px(14) + offset,
                self.icon.0,
                self.icon_size,
                self.icon_size,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        for text in &self.text {
            let color = if text.font == self._fonts[2].0 {
                palette.muted
            } else {
                palette.text
            };
            text.draw(dc, 0, color);
        }
        // Keep the status marker visible even when the context is ellipsized.
        rounded(
            dc,
            rect(px(46), px(42), px(60), px(56)),
            px(14),
            palette.surface,
        );
        rounded(
            dc,
            rect(px(48), px(44), px(58), px(54)),
            px(10),
            palette.status,
        );
        rounded(
            dc,
            rect(
                pad,
                self.divider,
                self.bounds.right - pad,
                self.divider + stroke,
            ),
            0,
            palette.border,
        );
        for (id, bounds) in [(CLOSE, self.close_bounds), (ACTION, self.action_bounds)] {
            let state = SendMessageW(GetDlgItem(hwnd, id as i32), BM_GETSTATE, 0, 0) as u32;
            self.paint_button(dc, bounds, id == CLOSE, state);
        }
    }

    unsafe fn paint_button(&self, dc: HDC, bounds: RECT, close: bool, state: u32) {
        let palette = self.palette.get();
        let pressed = state & BST_PUSHED != 0;
        let (label, fg, bg, font) = match (close, pressed) {
            (true, true) => ("×", palette.text, palette.tile, &self._fonts[0]),
            (true, false) => ("×", palette.muted, palette.surface, &self._fonts[0]),
            (false, false) => (
                self.action,
                palette.on_action,
                palette.action,
                &self._fonts[3],
            ),
            (false, true) => (self.action, palette.action, palette.tile, &self._fonts[3]),
        };
        rounded(dc, bounds, scale(16, self.dpi), bg);
        Text::new(label, bounds, LINE | DT_CENTER, font).draw(dc, 0, fg);
        if state & BST_FOCUS != 0 {
            let mut focus = bounds;
            let inset = scale(3, self.dpi);
            InflateRect(&mut focus, -inset, -inset);
            DrawFocusRect(dc, &focus);
        }
    }
}

fn scale(dip: i32, dpi: i32) -> i32 {
    (dip * dpi + 48) / 96
}

unsafe fn rounded(dc: HDC, bounds: RECT, diameter: i32, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    if diameter == 0 {
        FillRect(dc, &bounds, brush);
    } else {
        let old_brush = SelectObject(dc, brush);
        let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(
            dc,
            bounds.left,
            bounds.top,
            bounds.right,
            bounds.bottom,
            diameter,
            diameter,
        );
        SelectObject(dc, old_pen);
        SelectObject(dc, old_brush);
    }
    DeleteObject(brush);
}

unsafe fn register() -> io::Result<()> {
    // The desktop executable can already have a DPI context from its manifest.
    // Set this helper's UI thread explicitly before any window is created.
    if SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null() {
        return Err(io::Error::last_os_error());
    }
    let instance = GetModuleHandleW(std::ptr::null());
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: CLASS,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

unsafe fn show(card: &CardWindow, x: i32, y: i32) -> io::Result<HWND> {
    let instance = GetModuleHandleW(std::ptr::null());
    // The window borrows this state until destruction on this thread.
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
        CLASS,
        card.title.as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN,
        x,
        y,
        card.bounds.right,
        card.bounds.bottom,
        null_mut(),
        null_mut(),
        instance,
        (card as *const CardWindow).cast(),
    );
    if hwnd.is_null() {
        return Err(io::Error::last_os_error());
    }

    for (id, label, bounds) in [
        (CLOSE, card.close, card.close_bounds),
        (ACTION, card.action, card.action_bounds),
    ] {
        let button = CreateWindowExW(
            0,
            w!("BUTTON"),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            hwnd,
            id as usize as HMENU,
            instance,
            std::ptr::null(),
        );
        if button.is_null() {
            let error = io::Error::last_os_error();
            DestroyWindow(hwnd);
            return Err(error);
        }
    }
    if let Err(error) = card.render(hwnd, None) {
        DestroyWindow(hwnd);
        return Err(error);
    }
    card.painted.set(true);
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    if IsWindowVisible(hwnd) == 0 {
        DestroyWindow(hwnd);
        return Err(io::Error::other("could not paint notification"));
    }
    Ok(hwnd)
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let creation = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, creation.lpCreateParams as isize);
    }
    let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const CardWindow;
    if let Some(card) = state.as_ref() {
        match message {
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                // Defer relayout until the host is outside the native window callback.
                // A zero value requests a fresh work-area/monitor query only.
                let dpi = if message == WM_DPICHANGED {
                    (wparam & 0xffff) as i32
                } else {
                    card.pending_dpi.get().unwrap_or(0)
                };
                if card.pending_dpi.replace(Some(dpi)).is_none() {
                    PostMessageW(hwnd, WM_NULL, 0, 0);
                }
                if message == WM_SETTINGCHANGE {
                    card.retheme(hwnd, card.theme.get());
                }
                if message == WM_DPICHANGED {
                    return 0;
                }
            }
            WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                card.retheme(hwnd, card.theme.get());
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut paint);
                EndPaint(hwnd, &paint);
                let _ = card.render(hwnd, None);
                return 0;
            }
            WM_PRINT | WM_PRINTCLIENT => {
                let _ = card.render(hwnd, Some(wparam as HDC));
                return 0;
            }
            WM_DRAWITEM if matches!(wparam as u16, CLOSE | ACTION) => {
                if card.painted.get() {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                return 1;
            }
            WM_LBUTTONUP if card.target.is_some() => {
                if let Some(target) = &card.target {
                    target.activate();
                }
                DestroyWindow(hwnd);
                return 0;
            }
            WM_COMMAND if wparam >> 16 == BN_CLICKED as usize => match wparam as u16 {
                ACTION => {
                    if let Some(target) = &card.target {
                        target.activate();
                    }
                    DestroyWindow(hwnd);
                    return 0;
                }
                CLOSE => {
                    DestroyWindow(hwnd);
                    return 0;
                }
                _ => (),
            },
            WM_NCDESTROY => {
                card.closed.set(true);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            _ => (),
        }
    }
    DefWindowProcW(hwnd, message, wparam, lparam)
}
