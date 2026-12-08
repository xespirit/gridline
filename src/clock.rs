use std::{
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::{Alignment, Rect},
    style::Style,
    widgets::{
        Block, BorderType, Borders, Paragraph,
        canvas::{Canvas, Circle, Line},
    },
};

use crate::theme::{ACCENT, BACKGROUND, BLUE_LIGHT, BLUE_MUTED, MUTED};

const DIGITS: [&str; 10] = [
    "111101101101111",
    "010110010010111",
    "111001111100111",
    "111001111001111",
    "101101111001001",
    "111100111001111",
    "111100111101111",
    "111001001001001",
    "111101111101111",
    "111101111001111",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockMode {
    #[default]
    Digital,
    Analog,
}

#[derive(Default)]
pub struct Clock {
    pub mode: ClockMode,
    pub quit: bool,
}

impl Clock {
    pub fn event(&mut self, event: Event) {
        let Event::Key(key) = event else {
            return;
        };

        if key.kind == KeyEventKind::Release {
            return;
        }

        match key.code {
            KeyCode::Char('q' | 'Q') | KeyCode::Esc => self.quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit = true,
            KeyCode::Char('a' | 'A') => self.mode = ClockMode::Analog,
            KeyCode::Char('d' | 'D') => self.mode = ClockMode::Digital,
            KeyCode::Tab => {
                self.mode = if self.mode == ClockMode::Digital {
                    ClockMode::Analog
                } else {
                    ClockMode::Digital
                }
            }

            _ => {}
        }
    }

    pub fn render(&self, frame: &mut Frame, seconds: u64) {
        let area = frame.area();
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(Style::default().fg(ACCENT))
            .style(Style::default().bg(BACKGROUND))
            .title(" GRIDLINE CLOCK / UTC ");

        let inner = block.inner(area);
        frame.render_widget(block, area);

        let content = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(2),
        );

        let time = format_time(seconds);

        if content.width < 28 || content.height < 5 {
            frame.render_widget(
                Paragraph::new(time)
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(ACCENT)),
                Rect::new(
                    content.x,
                    content.y + content.height / 2,
                    content.width,
                    u16::from(content.height > 0),
                ),
            );
        } else if self.mode == ClockMode::Digital {
            render_digital(frame, content, &time);
        } else {
            render_analog(frame, content, seconds, &time);
        }

        if inner.height >= 2 {
            frame.render_widget(
                Paragraph::new("D Digital - A Analog - Tab Switch - Q Quit")
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(MUTED)),
                Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
            );
        }
    }
}

pub fn format_time(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn render_digital(frame: &mut Frame, area: Rect, time: &str) {
    let horizontal = (area.width / 28).clamp(1, 4);
    let vertical = horizontal.div_ceil(2).min(area.height / 5).max(1);
    let width = 27 * horizontal;
    let height = 5 * vertical;
    let mut left = area.x + area.width.saturating_sub(width) / 2;
    let top = area.y + area.height.saturating_sub(height) / 2;

    for byte in time.bytes() {
        let colon = byte == b':';
        let columns = if colon { 1 } else { 3 };

        for row in 0..5 {
            for column in 0..columns {
                let lit = if colon {
                    row == 1 || row == 3
                } else {
                    DIGITS[usize::from(byte - b'0')].as_bytes()[row * 3 + column] == b'1'
                };

                if lit {
                    frame.render_widget(
                        Block::default().style(Style::default().bg(if colon {
                            BLUE_MUTED
                        } else {
                            ACCENT
                        })),
                        Rect::new(
                            left + column as u16 * horizontal,
                            top + row as u16 * vertical,
                            horizontal,
                            vertical,
                        ),
                    );
                }
            }
        }

        left += (columns as u16 + 1) * horizontal;
    }
}

fn render_analog(frame: &mut Frame, area: Rect, seconds: u64, time: &str) {
    let seconds = (seconds % 86400) as f64;
    let diameter = area.width.min(area.height.saturating_mul(2));
    let face = Rect::new(
        area.x + (area.width - diameter) / 2,
        area.y,
        diameter,
        area.height,
    );

    let canvas = Canvas::default()
        .background_color(BACKGROUND)
        .x_bounds([-10.0, 10.0])
        .y_bounds([-10.0, 10.0])
        .paint(|context| {
            context.draw(&Circle {
                x: 0.0,
                y: 0.0,
                radius: 8.5,
                color: MUTED,
            });

            for tick in 0..12 {
                let angle = f64::from(tick) * std::f64::consts::TAU / 12.0;
                context.draw(&Line {
                    x1: angle.sin() * 7.7,
                    y1: angle.cos() * 7.7,
                    x2: angle.sin() * 8.5,
                    y2: angle.cos() * 8.5,
                    color: ACCENT,
                });
            }

            for (angle, length, color) in [
                (seconds / 43200.0, 4.5, ACCENT),
                (seconds / 3600.0, 6.2, BLUE_LIGHT),
                (seconds / 60.0, 7.1, BLUE_MUTED),
            ] {
                let angle = angle * std::f64::consts::TAU;
                context.draw(&Line {
                    x1: 0.0,
                    y1: 0.0,
                    x2: angle.sin() * length,
                    y2: angle.cos() * length,
                    color,
                });
            }

            context.print(-1.0, 9.0, "12");
            context.print(9.0, 0.0, "3");
            context.print(-0.5, -9.0, "6");
            context.print(-9.5, 0.0, "9");
        });

    frame.render_widget(canvas, face);
    frame.render_widget(
        Paragraph::new(format!("{time} UTC"))
            .alignment(Alignment::Center)
            .style(Style::default().fg(ACCENT)),
        Rect::new(area.x, area.bottom() - 1, area.width, 1),
    );
}

pub fn run(mode: ClockMode) -> Result<()> {
    crate::install_panic_hook();

    let _guard = crate::HostTerminal::enter()?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let mut clock = Clock { mode, quit: false };

    while !clock.quit {
        let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        terminal.draw(|frame| clock.render(frame, seconds))?;

        if event::poll(Duration::from_millis(250))? {
            clock.event(event::read()?);
        }
    }

    Ok(())
}
