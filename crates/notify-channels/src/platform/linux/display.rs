use x11rb::{
    connection::Connection,
    protocol::{
        randr::ConnectionExt as _,
        render::{ConnectionExt as _, PictType},
        xinerama::ConnectionExt as _,
        xproto::{ConnectionExt as _, VisualClass, Visualid, Window},
    },
    rust_connection::RustConnection,
};

type Bounds = [i32; 4];

fn select_monitor(monitors: impl Iterator<Item = (bool, Bounds)>) -> Option<Bounds> {
    let mut first = None;
    for (primary, bounds) in monitors {
        if bounds[2] <= 0 || bounds[3] <= 0 {
            continue;
        }
        if primary {
            return Some(bounds);
        }
        first.get_or_insert(bounds);
    }
    first
}

fn randr_monitor(conn: &RustConnection, root: Window) -> Option<Bounds> {
    let version = conn.randr_query_version(1, 5).ok()?.reply().ok()?;
    if (version.major_version, version.minor_version) >= (1, 5) {
        if let Ok(reply) = conn.randr_get_monitors(root, true).ok()?.reply() {
            if let Some(bounds) = select_monitor(reply.monitors.iter().map(|m| {
                (
                    m.primary,
                    [m.x.into(), m.y.into(), m.width.into(), m.height.into()],
                )
            })) {
                return Some(bounds);
            }
        }
    }
    // RandR 1.3 and 1.4 expose active outputs through their display controllers.
    let primary = conn
        .randr_get_output_primary(root)
        .ok()?
        .reply()
        .ok()?
        .output;
    let resources = conn
        .randr_get_screen_resources_current(root)
        .ok()?
        .reply()
        .ok()?;
    select_monitor(resources.crtcs.iter().filter_map(|&id| {
        let c = conn
            .randr_get_crtc_info(id, resources.config_timestamp)
            .ok()?
            .reply()
            .ok()?;
        Some((
            c.outputs.contains(&primary),
            [c.x.into(), c.y.into(), c.width.into(), c.height.into()],
        ))
    }))
}

fn intersect([x, y, w, h]: Bounds, [a, b, c, d]: Bounds) -> Option<Bounds> {
    let left = x.max(a);
    let top = y.max(b);
    let right = x.checked_add(w)?.min(a.checked_add(c)?);
    let bottom = y.checked_add(h)?.min(b.checked_add(d)?);
    if right <= left || bottom <= top {
        return None;
    }
    Some([left, top, right - left, bottom - top])
}

// _NET_WORKAREA describes the entire virtual desktop. It can trim a monitor
// for panels, but must never move the notification onto another monitor.
fn usable_area(root: Bounds, monitor: Option<Bounds>, work: Option<Bounds>) -> Bounds {
    let screen = monitor.and_then(|m| intersect(root, m)).unwrap_or(root);
    work.and_then(|w| intersect(screen, w)).unwrap_or(screen)
}

pub(super) fn primary_area(conn: &RustConnection, index: usize, work: Option<Bounds>) -> Bounds {
    let screen = &conn.setup().roots[index];
    let root = [
        0,
        0,
        screen.width_in_pixels.into(),
        screen.height_in_pixels.into(),
    ];
    let monitor = randr_monitor(conn, screen.root).or_else(|| {
        let reply = conn.xinerama_query_screens().ok()?.reply().ok()?;
        select_monitor(reply.screen_info.iter().map(|m| {
            (
                false,
                [
                    m.x_org.into(),
                    m.y_org.into(),
                    m.width.into(),
                    m.height.into(),
                ],
            )
        }))
    });
    usable_area(root, monitor, work)
}

// Depth 32 alone does not guarantee that a compositor will interpret the
// high byte as alpha. Check the compositor selection and the Render format.
pub(super) fn argb_visual(conn: &RustConnection, index: usize) -> Option<Visualid> {
    let name = format!("_NET_WM_CM_S{index}");
    let atom = conn
        .intern_atom(true, name.as_bytes())
        .ok()?
        .reply()
        .ok()?
        .atom;
    if atom == 0 || conn.get_selection_owner(atom).ok()?.reply().ok()?.owner == 0 {
        return None;
    }
    let formats = conn.render_query_pict_formats().ok()?.reply().ok()?;
    let depth = formats
        .screens
        .get(index)?
        .depths
        .iter()
        .find(|d| d.depth == 32)?;
    let visuals = &conn.setup().roots[index]
        .allowed_depths
        .iter()
        .find(|d| d.depth == 32)?
        .visuals;
    depth.visuals.iter().find_map(|v| {
        let fmt = formats.formats.iter().find(|f| f.id == v.format)?;
        let direct = fmt.direct;
        let visual = visuals.iter().find(|x| x.visual_id == v.visual)?;
        (fmt.type_ == PictType::DIRECT
            && visual.class == VisualClass::TRUE_COLOR
            && direct.alpha_mask == 255
            && direct.alpha_shift == 24
            && (visual.red_mask, visual.green_mask, visual.blue_mask) == (0xff0000, 0xff00, 0xff))
            .then_some(v.visual)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_hand_secondary_does_not_capture_notifications() {
        let root = [0, 0, 4480, 1440];
        let primary = [0, 0, 1920, 1080];
        let monitor = select_monitor([(false, [1920, 0, 2560, 1440]), (true, primary)].into_iter());
        assert_eq!(
            usable_area(root, monitor, Some([0, 0, 4480, 1040])),
            [0, 0, 1920, 1040]
        );
        assert_eq!(
            usable_area(root, monitor, Some([1920, 0, 2560, 1440])),
            primary
        );
        assert_eq!(usable_area(root, monitor, None), primary);
    }

    #[test]
    fn offset_primary_and_missing_primary_flag() {
        let root = [0, 0, 3840, 2160];
        let screens = [
            (false, [0, 0, 1920, 1080]),
            (true, [1920, 1080, 1920, 1080]),
        ];
        let monitor = select_monitor(screens.into_iter());
        assert_eq!(
            usable_area(root, monitor, Some([0, 0, 3840, 2120])),
            [1920, 1080, 1920, 1040]
        );
        assert_eq!(
            select_monitor(screens.map(|(_, s)| (false, s)).into_iter()),
            Some(screens[0].1)
        );
        assert_eq!(usable_area(root, None, Some([0, 0, i32::MAX, 0])), root);
    }
}
