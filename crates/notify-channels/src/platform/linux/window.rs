use super::{
    appearance, display,
    surface::{self, Action, Surface},
    Notice, ResultBox, Workspace,
};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use std::{
    io,
    time::{Duration, Instant},
};
use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        shape::{ConnectionExt as _, SK, SO},
        xproto::*,
        Event,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_WM_WINDOW_TYPE, _NET_WM_WINDOW_TYPE_NOTIFICATION,
        _NET_ACTIVE_WINDOW, _NET_CLIENT_LIST, _NET_WM_NAME, UTF8_STRING,
        _NET_CURRENT_DESKTOP, _NET_WORKAREA,
    }
}

impl Workspace {
    fn matches(&self, class: &str, title: &str) -> bool {
        let class = class.to_ascii_lowercase();
        let editor = matches!(
            class.trim_end_matches('\0').rsplit('\0').next(),
            Some("code" | "code-oss" | "codium" | "cursor")
        );
        let terminal = ["term", "konsole", "kitty", "alacritty", "tilix"]
            .iter()
            .any(|s| class.contains(s));
        let target = self.target.as_deref();
        ((editor && target != Some("terminal")) || (terminal && target != Some("vscode")))
            && self
                .folder
                .as_deref()
                .is_some_and(|s| !s.is_empty() && title.to_lowercase().contains(&s.to_lowercase()))
    }

    fn resolve(&self, conn: &RustConnection, atoms: &Atoms, root: Window) -> ResultBox<Window> {
        let list = conn
            .get_property(
                false,
                root,
                atoms._NET_CLIENT_LIST,
                AtomEnum::WINDOW,
                0,
                16384,
            )?
            .reply()?;
        let windows: Vec<_> = list.value32().ok_or("missing client list")?.collect();
        let origin = self
            .window
            .filter(|&id| self.target.as_deref() != Some("vscode") && windows.contains(&id));
        let selected = if let Some(id) = origin {
            id
        } else {
            let mut found = None;
            for id in windows {
                let class =
                    conn.get_property(false, id, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)?;
                let title =
                    conn.get_property(false, id, atoms._NET_WM_NAME, atoms.UTF8_STRING, 0, 1024)?;
                if let (Ok(class), Ok(title)) = (class.reply(), title.reply()) {
                    if self.matches(
                        &String::from_utf8_lossy(&class.value),
                        &String::from_utf8_lossy(&title.value),
                    ) {
                        if found.is_some() {
                            return Err("ambiguous workspace".into());
                        }
                        found = Some(id);
                    }
                }
            }
            found.ok_or("workspace not found")?
        };
        Ok(selected)
    }
}

fn activate(
    conn: &RustConnection,
    atoms: &Atoms,
    root: Window,
    selected: Window,
    time: Timestamp,
) -> ResultBox<()> {
    let event = ClientMessageEvent::new(32, selected, atoms._NET_ACTIVE_WINDOW, [2, time, 0, 0, 0]);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}

fn work_area(conn: &RustConnection, atoms: &Atoms, root: Window) -> Option<[i32; 4]> {
    let property = |atom: Atom, offset, length| {
        conn.get_property(false, root, atom, AtomEnum::CARDINAL, offset, length)
            .ok()?
            .reply()
            .ok()
    };
    let desktop = property(atoms._NET_CURRENT_DESKTOP, 0, 1)?
        .value32()?
        .next()?;
    let bounds = property(atoms._NET_WORKAREA, desktop.checked_mul(4)?, 4)?;
    let mut values = bounds.value32()?.map(|n| i32::try_from(n).ok());
    Some([
        values.next()??,
        values.next()??,
        values.next()??,
        values.next()??,
    ])
}

// A bounding shape would clip the antialiased edge on composited displays.
// There, only constrain mouse input so transparent corners are click-through.
fn round_corners(conn: &RustConnection, win: Window, image: &Surface, depth: u8) -> ResultBox<()> {
    if conn.extension_information("SHAPE")?.is_none() {
        return Ok(());
    }
    let kind = if depth == 32 {
        let version = conn.shape_query_version()?.reply()?;
        if (version.major_version, version.minor_version) < (1, 1) {
            return Ok(());
        }
        SK::INPUT
    } else {
        SK::BOUNDING
    };
    let r = image.radius;
    let mut rows = vec![Rectangle {
        x: 0,
        y: r as i16,
        width: image.width,
        height: image.height - 2 * r,
    }];
    for y in 0..r {
        let dy = f32::from(r - y) - 0.5;
        let inset = (f32::from(r) - (f32::from(r * r) - dy * dy).sqrt()).round() as u16;
        for row in [y, image.height - 1 - y] {
            rows.push(Rectangle {
                x: inset as i16,
                y: row as i16,
                width: image.width - 2 * inset,
                height: 1,
            });
        }
    }
    conn.shape_rectangles(SO::SET, kind, ClipOrdering::UNSORTED, win, 0, 0, &rows)?
        .check()?;
    Ok(())
}

fn upload(
    conn: &RustConnection,
    drawable: Drawable,
    depth: u8,
    gc: Gcontext,
    (x, y, width): (i16, i16, u16),
    pixels: &[u8],
) -> ResultBox<()> {
    // Split at scanline boundaries to stay below the server's request limit.
    let stride = usize::from(width) * 4;
    let rows = (conn.maximum_request_bytes() - 32) / stride;
    if rows == 0 {
        return Err("unsupported request size".into());
    }
    for (i, chunk) in pixels.chunks(rows * stride).enumerate() {
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            drawable,
            gc,
            width,
            (chunk.len() / stride) as u16,
            x,
            y + (i * rows) as i16,
            0,
            depth,
            chunk,
        )?
        .check()?;
    }
    Ok(())
}

pub(super) fn show(notice: Notice, ready: impl FnOnce() -> io::Result<()>) -> ResultBox<()> {
    let (conn, index) = x11rb::connect(None)?;
    let screen = &conn.setup().roots[index];
    let root = screen.root;
    let compatible = screen.root_depth == 24
        && conn.setup().image_byte_order == ImageOrder::LSB_FIRST
        && conn
            .setup()
            .pixmap_formats
            .iter()
            .any(|f| f.depth == 24 && f.bits_per_pixel == 32)
        && screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .any(|v| {
                v.visual_id == screen.root_visual
                    && (v.red_mask, v.green_mask, v.blue_mask) == (0xff0000, 0xff00, 0xff)
            });
    if !compatible {
        return Err("unsupported visual".into());
    }
    let atoms = Atoms::new(&conn)?.reply()?;
    let dpi = x11rb::resource_manager::new_from_default(&conn)
        .ok()
        .and_then(|db| db.get_string("Xft.dpi", "Xft.Dpi")?.parse::<f32>().ok())
        .filter(|dpi| dpi.is_finite())
        .unwrap_or(96.)
        .round()
        .clamp(96., 384.) as i32;
    let [x, y, w, h] = display::primary_area(&conn, index, work_area(&conn, &atoms, root));
    let target = notice
        .workspace
        .as_ref()
        .and_then(|ws| ws.resolve(&conn, &atoms, root).ok());
    let mut image = surface::draw(&notice, dpi, (w, h), target.is_some())?;
    let gap = (appearance::GAP * dpi + 48) / 96;
    let win = conn.generate_id()?;
    let pixmap = conn.generate_id()?;
    let gc = conn.generate_id()?;
    let (depth, visual, colormap) = if let Some(visual) = display::argb_visual(&conn, index) {
        let colormap = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)?
            .check()?;
        image.premultiply_corners();
        (32, visual, colormap)
    } else {
        (24, screen.root_visual, screen.default_colormap)
    };
    conn.create_pixmap(depth, pixmap, root, image.width, image.height)?
        .check()?;
    conn.create_gc(gc, pixmap, &CreateGCAux::new())?.check()?;
    upload(&conn, pixmap, depth, gc, (0, 0, image.width), &image.pixels)?;
    let attrs = CreateWindowAux::new()
        .background_pixmap(pixmap)
        .border_pixel(0)
        .colormap(colormap)
        .override_redirect(1)
        .event_mask(
            EventMask::BUTTON_RELEASE | EventMask::BUTTON_PRESS | EventMask::STRUCTURE_NOTIFY,
        );
    conn.create_window(
        depth,
        win,
        root,
        (x + w - i32::from(image.width) - gap) as i16,
        (y + h - i32::from(image.height) - gap) as i16,
        image.width,
        image.height,
        0,
        WindowClass::INPUT_OUTPUT,
        visual,
        &attrs,
    )?
    .check()?;
    conn.change_property32(
        PropMode::REPLACE,
        win,
        atoms._NET_WM_WINDOW_TYPE,
        AtomEnum::ATOM,
        &[atoms._NET_WM_WINDOW_TYPE_NOTIFICATION],
    )?;
    conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_CLASS,
        AtomEnum::STRING,
        b"termping\0TermPing\0",
    )?;
    conn.change_property8(
        PropMode::REPLACE,
        win,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"TermPing",
    )?;
    round_corners(&conn, win, &image, depth)?;
    conn.map_window(win)?.check()?;
    ready()?;

    let deadline = (notice.seconds > 0)
        .then(|| Instant::now() + Duration::from_secs(notice.seconds.min(3600)));
    let mut pressed = None;
    loop {
        let event = if let Some(end) = deadline {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if let Some(event) = conn.poll_for_event()? {
                event
            } else {
                let mut fds = [PollFd::new(conn.stream(), PollFlags::IN)];
                poll(&mut fds, Some(&Timespec::try_from(left)?))?;
                continue;
            }
        } else {
            conn.wait_for_event()?
        };
        match event {
            Event::ButtonPress(e) if e.detail == 1 => {
                pressed = image.hit(e.event_x, e.event_y);
                if let Some(patch) = image.pressed(e.event_x, e.event_y) {
                    let (x, y, w, _) = patch.geometry();
                    upload(&conn, win, depth, gc, (x, y, w), &patch.pixels)?;
                }
            }
            Event::ButtonRelease(e) if e.detail == 1 => {
                conn.clear_area(false, win, 0, 0, 0, 0)?.check()?;
                let action = pressed.take();
                if action != image.hit(e.event_x, e.event_y) {
                    continue;
                }
                match action {
                    Some(Action::Close) => break,
                    Some(Action::Activate) => {
                        if let Some(id) = target {
                            activate(&conn, &atoms, root, id, e.time)?;
                        }
                        break;
                    }
                    None => (),
                }
            }
            Event::DestroyNotify(_) => break,
            _ => (),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_matches_project_and_selected_window_family() {
        let mut workspace = Workspace {
            target: None,
            folder: Some("demo".into()),
            window: None,
        };
        assert!(workspace.matches("code\0Code\0", "Demo - Visual Studio Code"));
        assert!(!workspace.matches("code\0Code\0", "unrelated"));
        assert!(!workspace.matches("browser\0Firefox\0", "demo"));
        workspace.target = Some("terminal".into());
        assert!(!workspace.matches("code\0Code\0", "demo"));
        assert!(workspace.matches("kitty\0kitty\0", "demo"));
        workspace.target = Some("vscode".into());
        assert!(!workspace.matches("kitty\0kitty\0", "demo"));
    }
}
