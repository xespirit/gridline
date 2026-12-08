use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::Block,
};

use crate::{background::DesktopBackground, desktop::Desktop, geometry};

mod landscape;
mod patterns;

const GRADIENT_EDGE: (u8, u8, u8) = (6, 10, 17);
const GRADIENT_CENTER: (u8, u8, u8) = (10, 18, 30);
const LOGO_MIN_HEIGHT: u16 = 7;
const FULL_LOGO_MIN_WIDTH: u16 = 52;
const FULL_LOGO_MIN_HEIGHT: u16 = 12;
const LOGO_ACCENT: Color = Color::Rgb(58, 97, 129);
const LOGO_COLOR: Color = Color::Rgb(39, 70, 100);
const TAGLINE_COLOR: Color = Color::Rgb(45, 68, 94);
const COMPACT_LOGO: &str = "[ GRIDLINE ]";
const TAGLINE: &str = "T E R M I N A L   W O R K S P A C E";

const LOGO: [&str; 5] = [
    r"  ____ ____  ___ ____  _     ___ _   _ _____ ",
    r" / ___|  _ \|_ _|  _ \| |   |_ _| \ | | ____|",
    r"| |  _| |_) || || | | | |    | ||  \| |  _| ",
    r"| |_| |  _ < | || |_| | |___ | || |\  | |___",
    r" \____|_| \_\___|____/|_____|___|_| \_|_____|",
];

pub(super) fn blue_shade(row: u16, height: u16) -> Color {
    let span = u32::from(height.saturating_sub(1)).max(1);
    let distance = (u32::from(row) * 2).abs_diff(span);
    let weight = span.saturating_sub(distance);
    let channel = |edge: u8, center: u8| edge + (u32::from(center - edge) * weight / span) as u8;

    Color::Rgb(
        channel(GRADIENT_EDGE.0, GRADIENT_CENTER.0),
        channel(GRADIENT_EDGE.1, GRADIENT_CENTER.1),
        channel(GRADIENT_EDGE.2, GRADIENT_CENTER.2),
    )
}

pub(super) fn render_background(frame: &mut Frame, desktop: &Desktop) {
    let area = geometry::workspace(frame.area());

    let pattern: fn(&mut Frame, Rect, u64) = match desktop.background {
        DesktopBackground::NoBackground => return,
        DesktopBackground::Matrix => patterns::matrix,
        DesktopBackground::Stars => patterns::stars,
        DesktopBackground::Landscape => landscape::render,
        DesktopBackground::Circuit => patterns::circuit,
    };

    for row in 0..area.height {
        frame.render_widget(
            Block::default().style(Style::default().bg(blue_shade(row, area.height))),
            Rect::new(area.x, area.y + row, area.width, 1),
        );
    }

    pattern(frame, area, desktop.tick);
    render_wordmark(frame, area);
}

fn render_wordmark(frame: &mut Frame, area: Rect) {
    if area.height < LOGO_MIN_HEIGHT {
        return;
    }

    let mut lines = Vec::new();

    if area.width >= FULL_LOGO_MIN_WIDTH && area.height >= FULL_LOGO_MIN_HEIGHT {
        for (index, line) in LOGO.iter().enumerate() {
            let color = if index == LOGO.len() / 2 {
                LOGO_ACCENT
            } else {
                LOGO_COLOR
            };

            lines.push(Line::styled(*line, Style::default().fg(color)));
        }
    } else {
        lines.push(Line::styled(COMPACT_LOGO, Style::default().fg(LOGO_ACCENT)));
    }

    lines.push(Line::from(""));
    lines.push(Line::styled(TAGLINE, Style::default().fg(TAGLINE_COLOR)));

    let height = lines.len() as u16;
    let top = area.y + area.height.saturating_sub(height) / 2;

    // Draw only logo strokes so patterns remain visible in the negative space.
    for (row, line) in lines.iter().enumerate() {
        let left = area.x + area.width.saturating_sub(line.width() as u16) / 2;
        let characters = line.spans.iter().flat_map(|span| span.content.chars());

        for (column, character) in characters.take(usize::from(area.width)).enumerate() {
            if character != ' ' {
                frame.buffer_mut()[(left + column as u16, top + row as u16)]
                    .set_char(character)
                    .set_style(line.style);
            }
        }
    }
}
