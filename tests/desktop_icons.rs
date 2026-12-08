#[path = "support/header.rs"]
mod header;
mod support;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, Command, Desktop, DesktopIconLayout, DesktopLauncher, Dialog},
    geometry::{self, Layout},
    terminal::TerminalSession,
    theme, ui,
};
use portable_pty::CommandBuilder;
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Buffer,
    layout::{Position, Rect},
};

use support::{TempDirectory, wait_until};

const TEST_WIDTH: u16 = 120;
const TEST_HEIGHT: u16 = 40;

fn fixture() -> (TempDirectory, Desktop) {
    let directory = TempDirectory::new();
    let desktop = Desktop::with_area(
        directory.0.clone(),
        false,
        Rect::new(0, 0, TEST_WIDTH, TEST_HEIGHT),
    );

    (directory, desktop)
}

fn render(desktop: &mut Desktop) -> Buffer {
    let mut terminal =
        Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal.backend().buffer().clone()
}

fn key(desktop: &mut Desktop, code: KeyCode) {
    desktop.event(Event::Key(KeyEvent::new(code, KeyModifiers::NONE)));
}

fn cell(desktop: &Desktop, launcher: DesktopLauncher) -> Rect {
    DesktopIconLayout::new(geometry::workspace(desktop.area))
        .items
        .into_iter()
        .find(|(item, _)| *item == launcher)
        .unwrap()
        .1
}

fn click(desktop: &mut Desktop, point: Position) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column: point.x,
            row: point.y,
            modifiers: KeyModifiers::NONE,
        }));
    }
}

fn text(buffer: &Buffer, area: Rect) -> String {
    (area.y..area.bottom())
        .flat_map(|y| (area.x..area.right()).map(move |x| (x, y)))
        .map(|position| buffer[position].symbol())
        .collect()
}

#[test]
fn startup_shows_three_drawn_labeled_icons_without_selection_or_running_apps() {
    let (_directory, mut desktop) = fixture();
    let buffer = render(&mut desktop);
    let layout = DesktopIconLayout::new(geometry::workspace(desktop.area));
    assert_eq!(layout.items.len(), 3);
    assert!(!layout.compact);
    assert!(desktop.apps.is_empty());
    assert!(desktop.windows.is_empty());
    assert_eq!(desktop.desktop_selection, None);

    for ((launcher, area), shape) in layout.items.iter().zip(["╭──┬────╮", ">_", "≡╱"])
    {
        let content = text(&buffer, *area);
        assert!(content.contains(launcher.label()));
        assert!(content.contains(shape), "{launcher:?}: {content}");
        assert_ne!(buffer[(area.x, area.y)].bg, theme::SELECTION);
    }

    assert!(text(&buffer, buffer.area).contains("Arrows / Tab select"));
}

#[test]
fn keyboard_navigation_launches_only_when_no_window_has_focus_and_retains_selection() {
    let (_directory, mut desktop) = fixture();

    key(&mut desktop, KeyCode::Enter);
    assert!(desktop.apps.is_empty());

    for (code, expected) in [
        (KeyCode::Down, DesktopLauncher::Files),
        (KeyCode::Down, DesktopLauncher::Terminal),
        (KeyCode::Down, DesktopLauncher::Editor),
        (KeyCode::Up, DesktopLauncher::Terminal),
        (KeyCode::Left, DesktopLauncher::Terminal),
        (KeyCode::Right, DesktopLauncher::Terminal),
        (KeyCode::Home, DesktopLauncher::Files),
        (KeyCode::End, DesktopLauncher::Editor),
        (KeyCode::Tab, DesktopLauncher::Files),
        (KeyCode::BackTab, DesktopLauncher::Editor),
    ] {
        key(&mut desktop, code);
        assert_eq!(desktop.desktop_selection, Some(expected));
        assert!(desktop.apps.is_empty());
    }

    key(&mut desktop, KeyCode::Enter);
    assert_eq!(desktop.apps.len(), 1);
    let id = desktop.focused_app().unwrap();
    assert!(matches!(&desktop.apps[&id], App::Editor(_)));
    key(&mut desktop, KeyCode::Home);
    key(&mut desktop, KeyCode::Char('x'));
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Editor));
    desktop.command(Command::MinimizeAll);
    assert!(desktop.focused.is_none());
    key(&mut desktop, KeyCode::Home);
    key(&mut desktop, KeyCode::Enter);
    assert_eq!(desktop.apps.len(), 2);
    assert!(matches!(
        &desktop.apps[&desktop.focused_app().unwrap()],
        App::Files(_)
    ));
    let App::Editor(editor) = &desktop.apps[&id] else {
        panic!("expected retained editor");
    };
    assert_eq!(editor.text.lines(), &["x"]);
}

#[test]
fn single_click_selects_and_double_clicking_each_icon_launches_one_app() {
    for launcher in DesktopLauncher::ALL {
        let (directory, mut desktop) = fixture();
        let area = cell(&desktop, launcher);
        click(
            &mut desktop,
            Position::new(area.x + area.width / 2, area.bottom() - 1),
        );
        assert!(desktop.apps.is_empty(), "a single click only selects");
        assert_eq!(desktop.desktop_selection, Some(launcher));
        let selected = render(&mut desktop);
        assert_eq!(selected[(area.x, area.y)].bg, theme::SELECTION);
        click(&mut desktop, Position::new(area.x + area.width / 2, area.y));
        assert_eq!(desktop.apps.len(), 1);
        assert_eq!(desktop.windows.len(), 1);
        assert_eq!(desktop.desktop_selection, Some(launcher));
        let app = &desktop.apps[&desktop.focused_app().unwrap()];
        assert!(matches!(
            (launcher, app),
            (DesktopLauncher::Files, App::Files(_))
                | (DesktopLauncher::Terminal, App::Terminal(_))
                | (DesktopLauncher::Editor, App::Editor(_))
        ));

        wait_until(|| {
            desktop.poll();

            desktop.apps.values().all(|app| !matches!(app, App::Files(files) if files.panels.iter().any(|panel| panel.loading)))
        });
        assert!(directory.0.is_dir());
    }
}

#[test]
fn escape_and_blank_desktop_deselect_icons() {
    let (_directory, mut desktop) = fixture();
    let area = cell(&desktop, DesktopLauncher::Editor);
    let point = Position::new(area.x, area.y);
    click(&mut desktop, point);
    key(&mut desktop, KeyCode::Esc);
    assert_eq!(desktop.desktop_selection, None);
    key(&mut desktop, KeyCode::Enter);
    assert!(desktop.apps.is_empty());

    click(&mut desktop, point);
    let workspace = geometry::workspace(desktop.area);
    click(
        &mut desktop,
        Position::new(workspace.right() - 1, workspace.bottom() - 1),
    );
    assert_eq!(desktop.desktop_selection, None);
    key(&mut desktop, KeyCode::Enter);
    assert!(desktop.apps.is_empty());
    let buffer = render(&mut desktop);
    assert_ne!(buffer[(area.x, area.y)].bg, theme::SELECTION);
    key(&mut desktop, KeyCode::BackTab);
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Editor));
}

#[test]
fn intervening_input_and_menus_cancel_a_pending_double_click() {
    let (_directory, mut desktop) = fixture();
    let area = cell(&desktop, DesktopLauncher::Editor);
    let mouse = |kind| {
        Event::Mouse(MouseEvent {
            kind,
            column: area.x,
            row: area.y,
            modifiers: KeyModifiers::NONE,
        })
    };

    for event in [
        Event::Key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)),
        mouse(MouseEventKind::Drag(MouseButton::Left)),
        mouse(MouseEventKind::Down(MouseButton::Right)),
        mouse(MouseEventKind::ScrollUp),
        mouse(MouseEventKind::ScrollLeft),
        Event::Resize(100, TEST_HEIGHT),
        Event::Paste("ignored desktop paste".into()),
        Event::FocusLost,
    ] {
        let area = cell(&desktop, DesktopLauncher::Editor);
        click(&mut desktop, Position::new(area.x, area.y));
        desktop.event(event);
        let area = cell(&desktop, DesktopLauncher::Editor);
        click(&mut desktop, Position::new(area.x, area.y));
        assert!(desktop.apps.is_empty(), "interrupted clicks cannot launch");
        key(&mut desktop, KeyCode::Esc);
    }

    let area = cell(&desktop, DesktopLauncher::Editor);
    let point = Position::new(area.x, area.y);
    click(&mut desktop, point);
    desktop.menu = Some((gridline::desktop::APPS_MENU, 0));
    click(&mut desktop, point);
    assert!(desktop.menu.is_none());
    click(&mut desktop, point);
    assert!(desktop.apps.is_empty(), "a menu interrupts the click pair");
    click(&mut desktop, point);
    assert_eq!(desktop.apps.len(), 1);
}

#[test]
fn windows_and_modals_own_input_and_background_clicks_return_keyboard_control_to_icons() {
    let (_directory, mut desktop) = fixture();
    let icon = cell(&desktop, DesktopLauncher::Files);
    desktop.command(Command::Editor);
    let old = desktop.focused_app().unwrap();
    desktop.windows[0].floating = Rect::new(icon.x, icon.y, 40, 18);
    desktop.command(Command::Arrange(Layout::Floating));
    click(&mut desktop, Position::new(icon.x + 3, icon.y + 5));
    assert_eq!(
        desktop.apps.len(),
        1,
        "covered icons cannot launch through a window"
    );
    key(&mut desktop, KeyCode::Char('x'));
    let bounds = desktop.windows[0].rect;
    let workspace = geometry::workspace(desktop.area);
    click(
        &mut desktop,
        Position::new(workspace.right() - 1, workspace.bottom() - 1),
    );
    assert!(desktop.focused.is_none());
    assert_eq!(desktop.windows[0].rect, bounds);
    desktop.dialog = Some(Dialog::Help);
    key(&mut desktop, KeyCode::End);
    key(&mut desktop, KeyCode::Enter);
    assert_eq!(desktop.apps.len(), 1);
    assert_eq!(desktop.desktop_selection, None);
    desktop.menu = Some((gridline::desktop::APPS_MENU, 0));
    click(&mut desktop, Position::new(icon.x + 1, icon.bottom() - 1));
    assert_eq!(
        desktop.apps.len(),
        1,
        "dismissing a menu cannot also launch an icon"
    );
    key(&mut desktop, KeyCode::End);
    key(&mut desktop, KeyCode::Enter);
    assert_eq!(desktop.apps.len(), 2);
    let App::Editor(editor) = &desktop.apps[&old] else {
        panic!("retained editor");
    };
    assert_eq!(editor.text.lines(), &["x"]);
}

#[test]
fn layout_reflows_and_compacts_without_overlap_and_navigation_tracks_its_cells() {
    for (width, height) in [(120, 35), (40, 12), (12, 6), (60, 2), (3, 1)] {
        let workspace = Rect::new(0, 3, width, height);
        let layout = DesktopIconLayout::new(workspace);
        assert_eq!(layout.items.len(), 3);

        for (index, (launcher, area)) in layout.items.iter().enumerate() {
            assert_eq!(workspace.intersection(*area), *area);
            assert_eq!(layout.hit(Position::new(area.x, area.y)), Some(*launcher));
            assert_eq!(
                layout.hit(Position::new(area.right() - 1, area.bottom() - 1)),
                Some(*launcher)
            );
            assert!(
                layout
                    .items
                    .iter()
                    .skip(index + 1)
                    .all(|(_, other)| !area.intersects(*other))
            );
        }
    }

    let (_directory, mut desktop) = fixture();
    desktop.resize(Rect::new(0, 0, 40, 20));
    assert_eq!(
        DesktopIconLayout::new(geometry::workspace(desktop.area)).rows,
        1
    );
    key(&mut desktop, KeyCode::Right);
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Files));
    key(&mut desktop, KeyCode::Right);
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Terminal));
    key(&mut desktop, KeyCode::Right);
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Editor));
    desktop.resize(Rect::new(0, 0, TEST_WIDTH, TEST_HEIGHT));
    assert_eq!(desktop.desktop_selection, Some(DesktopLauncher::Editor));

    for (width, height) in [(1, 1), (2, 4), (12, 8), (40, 20)] {
        desktop.resize(Rect::new(0, 0, width, height));
        let buffer = render(&mut desktop);
        assert!(
            buffer
                .content
                .iter()
                .all(|cell| ratatui::text::Line::from(cell.symbol()).width() == 1)
        );
    }
}

#[cfg(unix)]
#[test]
fn real_desktop_icons_launch_editor_by_enter_and_files_and_terminal_by_double_click() {
    use std::{fs, os::unix::fs::PermissionsExt};

    let (directory, desktop) = fixture();
    let script = directory.0.join("launcher-shell");
    fs::write(
        &script,
        "#!/bin/sh\nprintf started >> shell-started\nprintf 'READY_LAUNCHER\\n'\nexec /bin/sh\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = CommandBuilder::new(env!("CARGO_BIN_EXE_gridline"));
    command.env("SHELL", &script);
    let mut host = TerminalSession::command(&directory.0, command).unwrap();
    host.resize(TEST_HEIGHT, TEST_WIDTH).unwrap();
    header::wait_for_header_clock(&mut host, TEST_WIDTH);
    assert!(!directory.0.join("shell-started").exists());
    host.write(b"\x1b[F\r").unwrap();
    wait_until(|| {
        host.poll().unwrap();
        host.parser
            .screen()
            .contents()
            .contains("Editor · untitled")
    });
    host.write(b"\x07w").unwrap();
    wait_until(|| {
        host.poll().unwrap();
        host.parser
            .screen()
            .contents()
            .contains("Arrows / Tab select")
    });

    for launcher in [DesktopLauncher::Files, DesktopLauncher::Terminal] {
        let area = cell(&desktop, launcher);
        let point = Position::new(area.x + area.width / 2, area.bottom() - 1);

        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            host.mouse(
                MouseEvent {
                    kind,
                    column: point.x,
                    row: point.y,
                    modifiers: KeyModifiers::NONE,
                },
                point.x,
                point.y,
            )
            .unwrap();
        }

        let expected = if launcher == DesktopLauncher::Files {
            "Files"
        } else {
            "READY_LAUNCHER"
        };
        wait_until(|| {
            host.poll().unwrap();
            host.parser.screen().contents().contains(expected)
        });

        if launcher == DesktopLauncher::Files {
            host.write(b"\x07w").unwrap();
            wait_until(|| {
                host.poll().unwrap();
                host.parser
                    .screen()
                    .contents()
                    .contains("Arrows / Tab select")
            });
        }
    }

    assert_eq!(
        fs::read_to_string(directory.0.join("shell-started")).unwrap(),
        "started"
    );
    host.write(b"printf 'ICON_%s\\n' WORKS\r").unwrap();
    wait_until(|| {
        host.poll().unwrap();
        host.parser.screen().contents().contains("ICON_WORKS")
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
