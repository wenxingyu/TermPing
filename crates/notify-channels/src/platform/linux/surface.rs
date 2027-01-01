use super::{appearance, Notice, ResultBox};
use cosmic_text::{
    fontdb, Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, SwashCache, Weight,
};
use std::{io::Cursor, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Close,
    Activate,
}

#[derive(Clone, Copy)]
struct Rect(i32, i32, i32, i32);

impl Rect {
    fn contains(self, x: i32, y: i32) -> bool {
        (self.0..self.0 + self.2).contains(&x) && (self.1..self.1 + self.3).contains(&y)
    }
}

pub(super) struct Pressed {
    bounds: Rect,
    pub pixels: Vec<u8>,
}

impl Pressed {
    pub fn geometry(&self) -> (i16, i16, u16, u16) {
        let Rect(x, y, w, h) = self.bounds;
        (x as i16, y as i16, w as u16, h as u16)
    }
}

pub(super) struct Surface {
    pub pixels: Vec<u8>,
    pub width: u16,
    pub height: u16,
    pub radius: u16,
    close: Pressed,
    button: Pressed,
    activate: bool,
}

impl Surface {
    // Apply coverage exactly once, after all opaque drawing. XRender expects
    // premultiplied colors, including fully zero RGB outside the window.
    pub fn premultiply_corners(&mut self) {
        let width = usize::from(self.width);
        let height = usize::from(self.height);
        let radius = usize::from(self.radius);
        for y in 0..radius {
            for x in 0..radius {
                let dx = (radius - x) as f32 - 0.5;
                let dy = (radius - y) as f32 - 0.5;
                let coverage = (radius as f32 + 0.5 - dx.hypot(dy)).clamp(0., 1.);
                if coverage == 1. {
                    continue;
                }
                let alpha = (255. * coverage).round() as u32;
                for row in [y, height - 1 - y] {
                    for col in [x, width - 1 - x] {
                        let offset = (row * width + col) * 4;
                        for c in &mut self.pixels[offset..offset + 3] {
                            *c = ((u32::from(*c) * alpha + 127) / 255) as u8;
                        }
                        self.pixels[offset + 3] = alpha as u8;
                    }
                }
            }
        }
    }

    pub fn pressed(&self, x: i16, y: i16) -> Option<&Pressed> {
        [&self.close, &self.button]
            .into_iter()
            .find(|p| p.bounds.contains(i32::from(x), i32::from(y)))
    }

    pub fn hit(&self, x: i16, y: i16) -> Option<Action> {
        let (x, y) = (i32::from(x), i32::from(y));
        if !(0..i32::from(self.width)).contains(&x) || !(0..i32::from(self.height)).contains(&y) {
            return None;
        }
        if self.close.bounds.contains(x, y) {
            Some(Action::Close)
        } else if self.activate {
            Some(Action::Activate)
        } else {
            self.button.bounds.contains(x, y).then_some(Action::Close)
        }
    }
}

#[derive(Clone, Copy)]
struct Font {
    size: i32,
    line: i32,
    weight: Weight,
}

const CARD_FAMILY: Family<'static> = Family::Name("TermPing Sans");

fn bundled_fonts() -> [fontdb::Source; 2] {
    // Share the embedded bytes without copying either font into a Vec.
    let fonts: [&'static [u8]; 2] = [
        include_bytes!("../../../fonts/TermPingSans-Regular.otf"),
        include_bytes!("../../../fonts/TermPingSans-Medium.otf"),
    ];
    fonts.map(|data| fontdb::Source::Binary(Arc::new(data)))
}

struct Painter {
    fonts: FontSystem,
    cache: SwashCache,
    width: i32,
    pixels: Vec<u8>,
}

// Paint onto an opaque BGRA surface. Depth-24 visuals ignore the alpha byte.
fn blend(pixels: &mut [u8], width: i32, x: i32, y: i32, color: Color) {
    if !(0..width).contains(&x) || y < 0 {
        return;
    }
    let offset = ((y * width + x) * 4) as usize;
    if let Some(pixel) = pixels.get_mut(offset..offset + 3) {
        let a = u32::from(color.a());
        for (dst, src) in pixel.iter_mut().zip([color.b(), color.g(), color.r()]) {
            *dst = ((u32::from(src) * a + u32::from(*dst) * (255 - a) + 127) / 255) as u8;
        }
    }
}

impl Painter {
    fn rounded(&mut self, Rect(x, y, w, h): Rect, radius: i32, rgb: u32) {
        for row in 0..h {
            for col in 0..w {
                let dx = radius - col.min(w - 1 - col);
                let dy = radius - row.min(h - 1 - row);
                let alpha = if dx > 0 && dy > 0 {
                    let d = (dx as f32 - 0.5).hypot(dy as f32 - 0.5);
                    ((radius as f32 + 0.5 - d).clamp(0., 1.) * 255.).round() as u32
                } else {
                    255
                };
                blend(
                    &mut self.pixels,
                    self.width,
                    x + col,
                    y + row,
                    Color(rgb | (alpha << 24)),
                );
            }
        }
    }

    fn patch(&self, bounds: Rect) -> Pressed {
        let Rect(x, y, w, h) = bounds;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = ((row * self.width + x) * 4) as usize;
            pixels.extend_from_slice(&self.pixels[start..start + (w * 4) as usize]);
        }
        Pressed { bounds, pixels }
    }

    fn icon(&mut self, source: &str, x: i32, y: i32, size: i32) -> ResultBox<()> {
        let mut reader = png::Decoder::new(Cursor::new(appearance::png(source))).read_info()?;
        let mut bytes = vec![0; reader.output_buffer_size().ok_or("invalid icon")?];
        let info = reader.next_frame(&mut bytes)?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
            return Err("expected RGBA icon".into());
        }
        // Average premultiplied samples so transparent logo edges stay clean.
        let scale = |v: i32, n: u32| (v * n as i32 / size) as usize;
        for row in 0..size {
            for col in 0..size {
                let mut sum = [0u32; 4];
                let mut count = 0;
                let top = scale(row, info.height);
                let left = scale(col, info.width);
                for sy in top..scale(row + 1, info.height).max(top + 1) {
                    for sx in left..scale(col + 1, info.width).max(left + 1) {
                        let pos = (sy * info.width as usize + sx) * 4;
                        let a = u32::from(bytes[pos + 3]);
                        for i in 0..3 {
                            sum[i] += u32::from(bytes[pos + i]) * a;
                        }
                        sum[3] += a;
                        count += 1;
                    }
                }
                if sum[3] > 0 {
                    let channel = |i: usize| (sum[i] / sum[3]) as u8;
                    blend(
                        &mut self.pixels,
                        self.width,
                        x + col,
                        y + row,
                        Color::rgba(channel(0), channel(1), channel(2), (sum[3] / count) as u8),
                    );
                }
            }
        }
        Ok(())
    }

    fn layout(&mut self, value: &str, font: Font, width: Option<i32>) -> Buffer {
        let mut b = Buffer::new(
            &mut self.fonts,
            Metrics::new(font.size as f32, font.line as f32),
        );
        b.set_size(&mut self.fonts, width.map(|v| v as f32), None);
        b.set_text(
            &mut self.fonts,
            value,
            &Attrs::new().family(CARD_FAMILY).weight(font.weight),
            Shaping::Advanced,
        );
        b
    }

    fn measure(&mut self, value: &str, font: Font) -> i32 {
        self.layout(value, font, None)
            .layout_runs()
            .next()
            .map_or(0, |r| r.line_w.ceil() as i32)
    }

    fn label(&mut self, value: &str, Rect(x, y, w, h): Rect, font: Font, color: u32, center: bool) {
        if value.is_empty() || w <= 0 {
            return;
        }
        let mut b = self.layout(value, font, None);
        let mut width = b.layout_runs().next().map_or(0., |r| r.line_w);
        if width > w as f32 {
            let available = (w - self.measure("…", font)) as f32;
            let end = b
                .layout_runs()
                .next()
                .and_then(|run| {
                    run.glyphs
                        .iter()
                        .take_while(|g| g.x + g.w <= available)
                        .map(|g| g.end)
                        .max()
                })
                .unwrap_or(0);
            b = self.layout(&format!("{}…", &value[..end]), font, None);
            width = b.layout_runs().next().map_or(0., |r| r.line_w);
        }
        let left = if center {
            x + (w - width.round() as i32) / 2
        } else {
            x
        };
        let top = y + (h - font.line) / 2;
        b.draw(
            &mut self.fonts,
            &mut self.cache,
            Color(0xff000000 | color),
            |dx, dy, _, _, c| {
                if (x..x + w).contains(&(left + dx)) && (y..y + h).contains(&(top + dy)) {
                    blend(&mut self.pixels, self.width, left + dx, top + dy, c);
                }
            },
        );
    }

    fn paragraph(
        &mut self,
        value: &str,
        Rect(x, y, w, h): Rect,
        font: Font,
        color: u32,
        gap: i32,
    ) -> i32 {
        let b = self.layout(value, font, Some(w));
        let mut lines = b.layout_runs().peekable();
        let mut top = y;
        while let Some(run) = lines.next() {
            let start = run.glyphs.iter().map(|g| g.start).min().unwrap_or(0);
            let end = run.glyphs.iter().map(|g| g.end).max().unwrap_or(0);
            let text = run.text[start..end].trim_end();
            let next = top
                + font.line
                + if lines.peek().is_some_and(|r| r.line_i != run.line_i) {
                    gap
                } else {
                    0
                };
            if next + font.line > y + h && lines.peek().is_some() {
                self.label(
                    &format!("{text}…"),
                    Rect(x, top, w, font.line),
                    font,
                    color,
                    false,
                );
                break;
            }
            self.label(text, Rect(x, top, w, font.line), font, color, false);
            if lines.peek().is_some() {
                top = next;
            }
        }
        top + font.line
    }
}

pub(super) fn draw(
    notice: &Notice,
    dpi: i32,
    area: (i32, i32),
    activate: bool,
) -> ResultBox<Surface> {
    let px = |v: i32| (v * dpi + 48) / 96;
    let width = px(appearance::WIDTH).min(area.0 - px(24));
    let available = area.1 - px(24);
    if width < px(220) || available < px(122) {
        return Err("work area too small".into());
    }
    let card = &notice.card;
    let colors = appearance::palette(notice.dark, notice.kind, |c| c);
    // Both the result and the optional task can reach their line limits.
    // Reserve the header, paragraph gaps and footer before painting.
    let canvas_height = px(appearance::HEADER_DIVIDER + 96)
        + px(appearance::body_limit(notice.kind, false))
        + if card.prompt.is_empty() {
            0
        } else {
            px(appearance::body_limit(notice.kind, true))
        };
    let mut p = Painter {
        // System fonts remain available for characters outside the subset.
        fonts: FontSystem::new_with_fonts(bundled_fonts()),
        cache: SwashCache::new(),
        width,
        // Leave solid border color under every edge. Blending the outside
        // against black before clipping produces isolated discolored pixels.
        pixels: (0xff000000 | colors.border)
            .to_le_bytes()
            .repeat((width * canvas_height) as usize),
    };
    let font = |size, line, weight| Font {
        size: px(size),
        line: px(line),
        weight,
    };
    let heading = font(16, 22, Weight::MEDIUM);
    let body = font(14, 20, Weight::NORMAL);
    let small = font(12, 16, Weight::NORMAL);
    let button_font = font(12, 18, Weight::MEDIUM);
    let pad = px(appearance::PAD);
    let right = width - pad;
    let close = Rect(right - px(28), px(10), px(28), px(28));
    let left = pad + px(50);
    let title_width = close.0 - px(8) - left;
    let heading_top = px(if card.context.is_empty() { 23 } else { 13 });
    let radius = px(appearance::RADIUS);
    let stroke = px(1);
    p.rounded(
        Rect(
            stroke,
            stroke,
            width - 2 * stroke,
            canvas_height - 2 * stroke,
        ),
        radius - stroke,
        colors.surface,
    );
    p.rounded(Rect(pad, px(14), px(40), px(40)), px(10), colors.tile);
    let size = px(appearance::icon_size(&notice.source));
    let offset = (px(40) - size) / 2;
    p.icon(&notice.source, pad + offset, px(14) + offset, size)?;
    p.rounded(Rect(px(46), px(42), px(14), px(14)), px(7), colors.surface);
    p.rounded(Rect(px(48), px(44), px(10), px(10)), px(5), colors.status);
    p.label(
        &card.heading,
        Rect(left, heading_top, title_width, px(22)),
        heading,
        colors.text,
        false,
    );
    p.label(
        &card.context,
        Rect(left, px(35), title_width, px(18)),
        small,
        colors.muted,
        false,
    );
    p.rounded(close, px(8), colors.tile);
    p.label("×", close, heading, colors.text, true);
    let pressed_close = p.patch(close);
    p.rounded(close, 0, colors.surface);
    p.label("×", close, heading, colors.muted, true);

    let mut bottom = px(56);
    for (value, task) in [(&card.result, false), (&card.prompt, true)] {
        if value.is_empty() {
            continue;
        }
        let top = bottom.max(px(appearance::HEADER_DIVIDER)) + px(10);
        let limit = (available - top - px(66)).min(px(appearance::body_limit(notice.kind, task)));
        let (left, font, color) = if task {
            (pad + px(32), small, colors.muted)
        } else {
            (pad, body, colors.body)
        };
        if limit < font.line {
            break;
        }
        if task {
            p.label(
                if card.english { "Task" } else { "任务" },
                Rect(pad, top, px(32), px(18)),
                small,
                colors.muted,
                false,
            );
        }
        bottom = p.paragraph(
            value,
            Rect(left, top, right - left, limit),
            font,
            color,
            px(4),
        );
    }
    if bottom > px(appearance::HEADER_DIVIDER) {
        p.rounded(
            Rect(pad, px(appearance::HEADER_DIVIDER), right - pad, stroke),
            0,
            colors.border,
        );
    }
    let divider = bottom + px(12);
    let footer = divider + px(10);
    let height = footer + px(30) + px(14);
    let action = appearance::action(activate, card.english);
    // Match the native button's 96 DPI width, expanding for wider fallback fonts.
    let native_width = match (activate, card.english) {
        (false, false) => 67,
        (false, true) => 75,
        (true, false) => 93,
        (true, true) => 155,
    };
    let button_width = (p.measure(action, button_font) + px(28))
        .max(px(native_width))
        .min(right - pad);
    let button = Rect(right - button_width, footer, button_width, px(30));
    p.rounded(Rect(pad, divider, right - pad, stroke), 0, colors.border);
    p.label(
        &appearance::footer(card, notice.kind, notice.timestamp),
        Rect(pad, footer, button.0 - px(8) - pad, px(30)),
        small,
        colors.muted,
        false,
    );
    p.rounded(button, px(8), colors.tile);
    p.label(action, button, button_font, colors.action, true);
    let pressed_button = p.patch(button);
    p.rounded(button, 0, colors.surface);
    p.rounded(button, px(8), colors.action);
    p.label(action, button, button_font, colors.on_action, true);
    // Mirror the top border into the footer's empty bottom margin.
    for y in 0..radius {
        let start = (y * width * 4) as usize;
        p.pixels.copy_within(
            start..start + width as usize * 4,
            ((height - 1 - y) * width * 4) as usize,
        );
    }
    p.pixels.truncate((height * width * 4) as usize);
    Ok(Surface {
        pixels: p.pixels,
        width: width as u16,
        height: height as u16,
        radius: radius as u16,
        close: pressed_close,
        button: pressed_button,
        activate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_faces_render_mixed_text_without_system_fonts() {
        let mut db = fontdb::Database::new();
        for source in bundled_fonts() {
            db.load_font_source(source);
        }
        assert_eq!(db.len(), 2);
        let mut fonts = FontSystem::new_with_locale_and_db("zh-CN".into(), db);
        for weight in [Weight::NORMAL, Weight::MEDIUM] {
            let mut buffer = Buffer::new(&mut fonts, Metrics::new(14., 19.));
            buffer.set_text(
                &mut fonts,
                "检查工作区 · Claude 3.1.2，耗时 1m 20s… ×",
                &Attrs::new().family(CARD_FAMILY).weight(weight),
                Shaping::Advanced,
            );
            let run = buffer.layout_runs().next().unwrap();
            assert!(!run.glyphs.is_empty());
            for glyph in run.glyphs {
                assert_ne!(glyph.glyph_id, 0);
                let face = fonts.db().face(glyph.font_id).unwrap();
                assert_eq!(Family::Name(&face.families[0].0), CARD_FAMILY);
                assert_eq!(face.weight, weight);
            }
        }
    }

    #[test]
    fn corners_are_symmetric_and_premultiplied() {
        for radius in [14, 21, 28] {
            let empty = || Pressed {
                bounds: Rect(0, 0, 0, 0),
                pixels: Vec::new(),
            };
            let mut image = Surface {
                pixels: [242, 232, 225, 255].repeat(100 * 64),
                width: 100,
                height: 64,
                radius,
                close: empty(),
                button: empty(),
                activate: false,
            };
            image.premultiply_corners();
            let pixel = |x: usize, y: usize| {
                let start = (y * 100 + x) * 4;
                &image.pixels[start..start + 4]
            };
            assert_eq!(pixel(0, 0), &[0; 4]);
            assert_eq!(pixel(50, 32), &[242, 232, 225, 255]);
            let mut partial = false;
            for y in 0..usize::from(radius) {
                for x in 0..usize::from(radius) {
                    let p = pixel(x, y);
                    assert_eq!(p, pixel(99 - x, y));
                    assert_eq!(p, pixel(x, 63 - y));
                    assert_eq!(p, pixel(99 - x, 63 - y));
                    assert!(p[3] <= pixel(x + 1, y)[3]);
                    assert!(p[..3].iter().all(|&c| c <= p[3]));
                    partial |= (1..255).contains(&p[3]);
                }
            }
            assert!(partial);
        }
    }
}
