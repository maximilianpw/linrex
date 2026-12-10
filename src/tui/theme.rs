use ratatui::style::{Color, Modifier, Style};
use ratatui_textarea::TextArea;

const fn hex(rgb: u32) -> Color {
    Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

pub const BG: Color = hex(0x0d1117);
pub const POPUP_BG: Color = hex(0x161b22);
pub const SELECTED_BG: Color = hex(0x262c36);
pub const HIGHLIGHT_BG: Color = hex(0x343b46);
pub const RULE: Color = hex(0x30363d);
pub const TEXT: Color = hex(0xe6edf3);
pub const MUTED: Color = hex(0x8b949e);
pub const SUBTLE: Color = hex(0x6e7681);
pub const RED: Color = hex(0xff7b72);
pub const ORANGE: Color = hex(0xffa657);
pub const YELLOW: Color = hex(0xe3b341);
pub const GREEN: Color = hex(0x7ee787);
pub const CYAN: Color = hex(0x56d4dd);
pub const BLUE: Color = hex(0x79c0ff);
pub const PURPLE: Color = hex(0xd2a8ff);
pub const PINK: Color = hex(0xff9bce);

const HUE_BANDS: [(f32, Color); 8] = [
    (15.0, RED),
    (40.0, ORANGE),
    (70.0, YELLOW),
    (155.0, GREEN),
    (205.0, CYAN),
    (255.0, BLUE),
    (290.0, PURPLE),
    (345.0, PINK),
];
const STATUS_GREYS: [Color; 3] = [TEXT, MUTED, SUBTLE];

/// Linear lets teams pick any status color. The palette is muted, so match colored
/// statuses by hue band and grey ones by brightness rather than by RGB distance.
pub fn status_color(linear_hex: &str) -> Color {
    let digits = linear_hex.trim_start_matches('#');
    let rgb = match u32::from_str_radix(digits, 16) {
        Ok(rgb) if digits.len() == 6 => rgb,
        _ => return MUTED,
    };
    let (hue, saturation, value) = hsv(hex(rgb));
    if saturation < 0.2 {
        return nearest(&STATUS_GREYS, |color| (hsv(color).2 - value).abs());
    }
    HUE_BANDS
        .iter()
        .find(|(upper, _)| hue < *upper)
        .map_or(RED, |(_, color)| *color)
}

fn nearest(palette: &[Color], distance: impl Fn(Color) -> f32) -> Color {
    palette
        .iter()
        .copied()
        .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(MUTED)
}

fn hsv(color: Color) -> (f32, f32, f32) {
    let Color::Rgb(r, g, b) = color else {
        return (0.0, 0.0, 0.0);
    };
    let (r, g, b) = (
        f32::from(r) / 255.0,
        f32::from(g) / 255.0,
        f32::from(b) / 255.0,
    );
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let saturation = if max == 0.0 { 0.0 } else { delta / max };
    (hue, saturation, max)
}

pub fn editor(placeholder: &str) -> TextArea<'static> {
    let mut editor = TextArea::default();
    editor.set_style(Style::new().fg(TEXT));
    editor.set_cursor_line_style(Style::new());
    editor.set_cursor_style(Style::new().fg(BG).bg(TEXT));
    editor.set_selection_style(Style::new().bg(HIGHLIGHT_BG));
    editor.set_placeholder_style(Style::new().fg(SUBTLE).add_modifier(Modifier::ITALIC));
    editor.set_placeholder_text(placeholder);
    editor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_linear_status_colors_to_palette() {
        assert_eq!(status_color("#f2c94c"), YELLOW);
        assert_eq!(status_color("#5e6ad2"), BLUE);
        assert_eq!(status_color("#bec2c8"), MUTED);
        assert_eq!(status_color("#e2e2e2"), TEXT);
        assert_eq!(status_color("#6b6f76"), SUBTLE);
        assert_eq!(status_color("#26b5ce"), CYAN);
        assert_eq!(status_color("#eb5757"), RED);
        assert_eq!(status_color("#0f783c"), GREEN);
        assert_eq!(status_color("#4cb782"), GREEN);
        assert_eq!(status_color("#fc7840"), ORANGE);
        assert_eq!(status_color("#f43f5e"), RED);
        assert_eq!(status_color("not a color"), MUTED);
    }
}
