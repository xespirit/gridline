use ratatui::{Frame, layout::Rect, style::Color};

use super::patterns::seed;

const COORDINATE_SCALE: u32 = 1_000;
const SKY_STAR_SPARSITY: u64 = 97;
const SKY_STAR: char = '·';
const SKY_STAR_COLOR: Color = Color::Rgb(30, 50, 72);
const RIDGE_EDGE: char = '▄';
const MOON_COLOR: Color = Color::Rgb(73, 104, 132);
const MOON_MIN_WIDTH: u16 = 48;
const MOON_MIN_HEIGHT: u16 = 18;
const MOON_POSITION: (u32, u32) = (800, 140);
const MOON: [&str; 4] = ["  ▄██▄", " ███▀ ", " ███▄ ", "  ▀██▀"];
const FAR_RIDGE: &[(u16, u16)] = &[
    (0, 600),
    (140, 410),
    (260, 580),
    (410, 300),
    (560, 550),
    (690, 380),
    (850, 560),
    (1_000, 450),
];
const MIDDLE_RIDGE: &[(u16, u16)] = &[
    (0, 800),
    (160, 560),
    (340, 740),
    (520, 480),
    (710, 720),
    (880, 540),
    (1_000, 680),
];
const FRONT_RIDGE: &[(u16, u16)] = &[
    (0, 960),
    (200, 730),
    (390, 900),
    (640, 650),
    (860, 850),
    (1_000, 740),
];
const RIDGES: [(&[(u16, u16)], Color); 3] = [
    (FAR_RIDGE, Color::Rgb(14, 30, 48)),
    (MIDDLE_RIDGE, Color::Rgb(10, 24, 39)),
    (FRONT_RIDGE, Color::Rgb(5, 14, 25)),
];

fn ridge_height(column: u16, area: Rect, points: &[(u16, u16)]) -> u16 {
    let position = u32::from(column) * COORDINATE_SCALE / u32::from(area.width.max(1));

    for pair in points.windows(2) {
        let (left, top) = pair[0];
        let (right, bottom) = pair[1];

        if position <= u32::from(right) {
            let distance = (position - u32::from(left)) as i32;
            let slope = i32::from(bottom) - i32::from(top);
            let height = i32::from(top) + slope * distance / i32::from(right - left);

            return (height as u32 * u32::from(area.height) / COORDINATE_SCALE) as u16;
        }
    }

    area.height
}

pub(super) fn render(frame: &mut Frame, area: Rect, _tick: u64) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            if seed(x - area.x, y - area.y).is_multiple_of(SKY_STAR_SPARSITY) {
                frame.buffer_mut()[(x, y)]
                    .set_char(SKY_STAR)
                    .set_fg(SKY_STAR_COLOR);
            }
        }
    }

    if area.width >= MOON_MIN_WIDTH && area.height >= MOON_MIN_HEIGHT {
        let left = area.x + (u32::from(area.width) * MOON_POSITION.0 / COORDINATE_SCALE) as u16;
        let top = area.y + (u32::from(area.height) * MOON_POSITION.1 / COORDINATE_SCALE) as u16;

        for (row, line) in MOON.iter().enumerate() {
            for (column, symbol) in line.chars().enumerate() {
                if symbol != ' ' {
                    frame.buffer_mut()[(left + column as u16, top + row as u16)]
                        .set_char(symbol)
                        .set_fg(MOON_COLOR);
                }
            }
        }
    }

    for (points, color) in RIDGES {
        for column in 0..area.width {
            let top = area.y + ridge_height(column, area, points);
            let x = area.x + column;

            if top < area.bottom() {
                frame.buffer_mut()[(x, top)]
                    .set_char(RIDGE_EDGE)
                    .set_fg(color);

                for y in top + 1..area.bottom() {
                    frame.buffer_mut()[(x, y)].set_char(' ').set_bg(color);
                }
            }
        }
    }
}
