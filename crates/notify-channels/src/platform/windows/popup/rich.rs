//! Small, bounded GDI layout for mixed-font completion previews.
use super::*;
use crate::markdown::Style;
use unicode_segmentation::UnicodeSegmentation;

pub(super) unsafe fn layout(
    dc: HDC,
    card: &DesktopCard,
    bounds: RECT,
    dpi: i32,
    [body, bold, code, muted]: [&Font; 4],
    text: &mut Vec<Text>,
) -> i32 {
    let px = |dip| scale(dip, dpi);
    let height = px(20).min(bounds.bottom - bounds.top);
    let mut y = bounds.top;
    let mut x = bounds.left;
    let mut first = text.len();
    let mut spans = std::iter::once((0, Style::Body))
        .chain(card.styles.iter().copied())
        .filter(|(at, _)| card.result.is_char_boundary(*at))
        .peekable();
    let mut omitted = false;

    // Use the same GDI metrics for measuring and painting. Fall back to
    // graphemes for long paths, keeping emoji and combining marks intact.
    let parts = std::iter::from_fn(|| {
        let (at, style) = spans.next()?;
        let end = spans.peek().map_or(card.result.len(), |s| s.0);
        Some((style, card.result.get(at..end).unwrap_or_default()))
    })
    .flat_map(|(style, span)| span.split_word_bounds().map(move |part| (style, part)));
    for (style, part) in parts {
        let font = match style {
            Style::Body => body,
            Style::Strong => bold,
            Style::Code => code,
            Style::Muted => muted,
        };
        let mut rest = part;
        while !rest.is_empty() {
            let newline = rest == "\n";
            let mut piece = Text::new(rest, rect(x, y, bounds.right, y + height), LINE, font);
            let mut width = piece.measure(dc);
            if newline || (x > bounds.left && x + width > bounds.right) {
                let next = y + height + if newline { px(4) } else { 0 };
                if next + height > bounds.bottom {
                    omitted = true;
                    break;
                }
                y = next;
                first = text.len();
                x = bounds.left;
                if newline || rest.trim().is_empty() {
                    break;
                }
                continue;
            }
            if x == bounds.left && rest.trim().is_empty() {
                break;
            }
            if width > bounds.right - x {
                let mut end = 0;
                for (i, g) in rest.grapheme_indices(true) {
                    let candidate = Text::new(&rest[..i + g.len()], piece.bounds, LINE, font);
                    let size = candidate.measure(dc);
                    if end > 0 && size > bounds.right - x {
                        break;
                    }
                    end = i + g.len();
                    piece = candidate;
                    width = size.min(bounds.right - x);
                }
                rest = &rest[end..];
            } else {
                rest = "";
            }
            x += width;
            piece.bounds.right = x;
            if let Some(last) = text[first..]
                .last_mut()
                .filter(|last| last.font == piece.font)
            {
                last.value.extend(piece.value);
                last.bounds.right = x;
            } else {
                text.push(piece);
            }
        }
        if omitted {
            break;
        }
    }
    if omitted {
        let mut dots = Text::new(
            "…",
            rect(bounds.left, y, bounds.right, y + height),
            LINE,
            body,
        );
        let edge = bounds.right - dots.measure(dc);
        while text.len() > first && text.last().unwrap().bounds.left >= edge {
            text.pop();
        }
        if let Some(last) = text[first..].last_mut() {
            if last.bounds.right > edge {
                // Let DrawText ellipsize the last run once.
                last.bounds.right = bounds.right;
                last.value.push('…' as u16);
                return y + height;
            }
            dots.bounds.left = last.bounds.right;
        }
        text.push(dots);
    }
    y + height
}
