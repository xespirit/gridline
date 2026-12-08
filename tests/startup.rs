#[path = "support/header.rs"]
mod header;
mod support;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gridline::{
    background::DesktopBackground,
    desktop::{App, Command, Desktop, LAYOUT_MENU, menu_items},
    geometry::{self, Layout},
    terminal::TerminalSession,
    ui,
};
use portable_pty::CommandBuilder;
use ratatui::{Terminal, backend::TestBackend};

use support::{TempDirectory, wait_until};

#[test]
fn startup_is_an_empty_floating_desktop_with_stars_and_a_checked_first_layout_item() {
    let directory = TempDirectory::new();

    for collect_metrics in [false, true] {
        let mut desktop = Desktop::new(directory.0.clone(), collect_metrics);
        assert_eq!(Layout::default(), Layout::Floating);
        assert_eq!(desktop.layout, Layout::Floating);
        assert_eq!(desktop.background, DesktopBackground::Stars);
        assert!(desktop.apps.is_empty());
        assert!(desktop.windows.is_empty());
        assert!(desktop.focused.is_none());
        assert!(!desktop.command_enabled(Command::Next));
        assert!(!desktop.command_enabled(Command::Close));
        assert_eq!(
            menu_items(LAYOUT_MENU)[0],
            ("Floating desktop", Command::Arrange(Layout::Floating))
        );
        desktop.menu = Some((LAYOUT_MENU, 1));
        let mut terminal =
            Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
        terminal
            .draw(|frame| ui::render(frame, &mut desktop))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let body = ui::menu_body(ui::menu_rect(LAYOUT_MENU, &desktop));
        let first: String = (body.x..body.right())
            .map(|x| buffer[(x, body.y)].symbol())
            .collect();
        assert!(first.contains("✓ Floating desktop"));

        if collect_metrics {
            wait_until(|| {
                desktop.poll();

                !desktop.metrics.host.is_empty()
            });
            assert!(desktop.apps.is_empty());
            assert!(desktop.windows.is_empty());
        }
    }
}

#[test]
fn apps_open_only_when_requested_and_the_first_window_uses_floating_bounds() {
    let directory = TempDirectory::new();
    let mut desktop = Desktop::new(directory.0.clone(), false);
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL,
    )));
    desktop.event(Event::Key(KeyEvent::new(
        KeyCode::Char('f'),
        KeyModifiers::NONE,
    )));
    assert_eq!(desktop.apps.len(), 1);
    assert_eq!(desktop.windows.len(), 1);
    assert!(matches!(desktop.apps.values().next(), Some(App::Files(_))));
    assert_eq!(desktop.layout, Layout::Floating);
    let window = &desktop.windows[0];
    let workspace = geometry::workspace(desktop.area);
    assert!(window.is_floating(desktop.layout));
    assert!(window.rect.width < workspace.width);
    assert!(window.rect.height < workspace.height);
    desktop.command(Command::Arrange(Layout::Commander));
    assert_eq!(desktop.apps.len(), 1);
    assert_eq!(desktop.windows.len(), 1);
}

#[cfg(unix)]
#[test]
fn real_startup_runs_no_shell_and_apps_can_be_opened_then_resized_and_closed() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let directory = TempDirectory::new();
    let marker = directory.0.join("shell-started");
    let shell = directory.0.join("test-shell");
    fs::write(
        &shell,
        "#!/bin/sh\nprintf started > shell-started\nexec /bin/sh\n",
    )
    .unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", &shell);
    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(40, 160).unwrap();
    header::wait_for_header_clock(&mut host, 160);
    assert!(!marker.exists());
    let screen = host.parser.screen().contents();
    assert!(screen.contains("DESKTOP"));
    assert!(!screen.contains("Terminal ·"));
    assert!(!screen.contains("┌ Files "));
    assert!(screen.contains("File Manager"));
    assert!(screen.contains("Text Editor"));
    host.write(b"\x07e").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.parser.screen().contents().contains("Editor")
    });
    assert!(!marker.exists());
    host.write(b"\x07t").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        marker.exists() && host.parser.screen().contents().contains("Terminal")
    });
    host.resize(35, 140).unwrap();
    header::wait_for_header_clock(&mut host, 140);
    host.write(b"\x07qy").unwrap();
    wait_until(|| {
        host.poll().unwrap();

        host.exited && !host.parser.screen().alternate_screen()
    });
    assert_eq!(host.status, "exited 0");
}
