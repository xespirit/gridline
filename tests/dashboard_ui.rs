#[path = "support/commander.rs"]
mod commander;
mod support;

use gridline::{
    desktop::{App, Command, Metrics},
    geometry::{self, Layout},
    theme, ui,
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect, style::Color};

use support::{TempDirectory, wait_until};

fn luminance(color: Color) -> f64 {
    let Color::Rgb(red, green, blue) = color else {
        panic!("dashboard uses RGB colors")
    };

    let linear = |channel: u8| {
        let value = f64::from(channel) / 255.0;

        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };

    0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
}

#[test]
fn dashboard_gauge_titles_are_padded_and_readable_at_every_fill_level_and_focus() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 160, 50));
    desktop.command(Command::Dashboard);

    let dashboard = desktop.focused.unwrap();
    let files = desktop.windows[0].id;
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(
            |app| !matches!(app, App::Files(files) if files.panels.iter().any(|pane| pane.loading)),
        )
    });

    for layout in [Layout::Commander, Layout::Dashboard] {
        desktop.command(Command::Arrange(layout));

        for (cpu, memory) in [
            (0.0, 0),
            (42.0, 1024 * 1024 * 1024),
            (100.0, 4 * 1024 * 1024 * 1024),
        ] {
            desktop.metrics = Metrics {
                cpu,
                memory,
                total: 4 * 1024 * 1024 * 1024,
                host: "test-host".into(),
                ..Metrics::default()
            };

            for focus in [dashboard, files] {
                desktop.focus(focus);

                let mut terminal = Terminal::new(TestBackend::new(160, 50)).unwrap();
                terminal
                    .draw(|frame| ui::render(frame, &mut desktop))
                    .unwrap();

                let window = desktop
                    .windows
                    .iter()
                    .find(|window| matches!(desktop.apps[&window.app], App::Dashboard))
                    .unwrap();

                let content = geometry::content(window.rect);
                let buffer = terminal.backend().buffer();

                for y in [content.y, content.y + 3, content.y + 7] {
                    assert!(
                        (content.x..content.right())
                            .all(|x| buffer[(x, y)].symbol().trim().is_empty()),
                        "dashboard groups need a blank row"
                    );
                }

                assert_eq!(buffer[(content.x + 2, content.y + 1)].symbol(), "t");

                for (offset, caption) in [
                    (4, "CPU LOAD".to_owned()),
                    (
                        8,
                        format!(
                            "MEMORY · {} / {}",
                            ui::human_size(memory),
                            ui::human_size(desktop.metrics.total)
                        ),
                    ),
                ] {
                    let y = content.y + offset;
                    let row: String = (content.x..content.right())
                        .map(|x| buffer[(x, y)].symbol())
                        .collect();

                    assert!(
                        row.contains(&format!(" {caption} ")),
                        "missing title padding: {row:?}"
                    );

                    let text = &buffer[(content.x + 4, y)];
                    assert_eq!(text.bg, theme::PANEL);

                    let foreground = luminance(text.fg);
                    let background = luminance(text.bg);
                    let lighter = foreground.max(background) + 0.05;
                    let darker = foreground.min(background) + 0.05;
                    let contrast = lighter / darker;

                    assert!(
                        contrast >= 7.0,
                        "dashboard caption contrast is {contrast:.2}:1"
                    );
                    assert_ne!(
                        text.fg,
                        buffer[(content.right() - 3, y)].fg,
                        "caption must not inherit the dark border color"
                    );
                }
            }
        }
    }
}

#[test]
fn short_dashboard_windows_keep_both_gauges_inside_the_padded_content() {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        gridline::desktop::DEFAULT_DESKTOP_AREA,
    );
    desktop.command(Command::Dashboard);
    desktop.metrics = Metrics {
        cpu: 42.0,
        memory: 1024 * 1024 * 1024,
        total: 4 * 1024 * 1024 * 1024,
        host: "a-hostname-longer-than-a-narrow-window".into(),
        ..Metrics::default()
    };

    for width in [30, 60, 100] {
        for content_height in 8..=12 {
            let height = content_height + 7;
            desktop.resize(Rect::new(0, 0, width, height));

            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| ui::render(frame, &mut desktop))
                .unwrap();

            let window = desktop
                .windows
                .iter()
                .find(|window| Some(window.id) == desktop.focused)
                .unwrap();

            let content = geometry::content(window.rect);
            let buffer = terminal.backend().buffer();
            let rows: Vec<String> = (content.y..content.bottom())
                .map(|y| {
                    (content.x..content.right())
                        .map(|x| buffer[(x, y)].symbol())
                        .collect()
                })
                .collect();

            let cpu = rows
                .iter()
                .position(|row| row.contains(" CPU LOAD "))
                .expect("CPU title fits");

            let memory = rows
                .iter()
                .position(|row| row.contains(" MEMORY "))
                .expect("memory title fits");

            assert!(cpu + 3 <= memory, "gauges must not overlap");
            assert!(memory + 3 <= rows.len(), "memory gauge must fit completely");

            if content.height >= 10 {
                assert!(rows.first().unwrap().trim().is_empty());
                assert!(rows.last().unwrap().trim().is_empty());
            }

            for y in content.y..content.bottom() {
                for x in [
                    content.x,
                    content.x + 1,
                    content.right() - 2,
                    content.right() - 1,
                ] {
                    assert!(
                        buffer[(x, y)].symbol().trim().is_empty(),
                        "dashboard needs horizontal padding at {x},{y}"
                    );
                }
            }
        }
    }
}
