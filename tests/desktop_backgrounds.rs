#[path = "support/commander.rs"]
mod commander;
mod support;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    background::DesktopBackground,
    desktop::{
        APPS_MENU, App, Command, DESKTOP_MENU, Desktop, DesktopIconLayout, MENUS, menu_items,
    },
    geometry::{self, Layout},
    theme, ui,
};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect};

use support::{TempDirectory, wait_until};

const TEST_WIDTH: u16 = 120;
const TEST_HEIGHT: u16 = 40;
const ANIMATION_SAMPLE_TICK: u64 = 24;

fn fixture() -> (TempDirectory, Desktop) {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(
        directory.0.clone(),
        false,
        Rect::new(0, 0, TEST_WIDTH, TEST_HEIGHT),
    );
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| matches!(app, App::Files(files) if files.panels.iter().all(|panel| !panel.loading)))
    });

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

fn assert_checked(desktop: &mut Desktop, expected: DesktopBackground) {
    let chosen = DesktopBackground::ALL
        .iter()
        .position(|background| *background == expected)
        .unwrap();
    desktop.menu = Some((DESKTOP_MENU, (chosen + 1) % DesktopBackground::ALL.len()));
    let buffer = render(desktop);
    let body = ui::menu_body(ui::menu_rect(DESKTOP_MENU, desktop));

    for (index, background) in DesktopBackground::ALL.iter().enumerate() {
        let row: String = (body.x..body.right())
            .map(|x| buffer[(x, body.y + index as u16)].symbol())
            .collect();
        assert!(row.contains(background.name()));
        assert_eq!(row.contains('✓'), *background == expected, "{row}");
    }
}

#[test]
fn desktop_menu_selects_one_background_by_keyboard_mouse_and_direct_command() {
    let (_directory, mut desktop) = fixture();
    assert_eq!(MENUS[DESKTOP_MENU], "Desktop");
    assert!(
        !menu_items(DESKTOP_MENU)
            .iter()
            .any(|(_, command)| *command == Command::Dashboard)
    );
    assert!(
        menu_items(APPS_MENU)
            .iter()
            .any(|(_, command)| *command == Command::Dashboard)
    );
    assert_eq!(desktop.background, DesktopBackground::Stars);
    assert_eq!(
        menu_items(DESKTOP_MENU)[0],
        ("Stars", Command::SetBackground(DesktopBackground::Stars))
    );
    assert!(
        menu_items(DESKTOP_MENU)
            .iter()
            .any(|(name, command)| *name == "No background"
                && *command == Command::SetBackground(DesktopBackground::NoBackground))
    );
    assert!(
        !menu_items(DESKTOP_MENU)
            .iter()
            .any(|(name, _)| *name == "Waves")
    );
    assert_checked(&mut desktop, DesktopBackground::Stars);

    for (index, background) in DesktopBackground::ALL.into_iter().enumerate() {
        desktop.menu = Some((DESKTOP_MENU, 0));
        key(
            &mut desktop,
            KeyCode::Char(background.menu_key().to_ascii_uppercase()),
        );
        assert_eq!(desktop.background, background);
        assert!(desktop.menu.is_none());
        assert_checked(&mut desktop, background);
        let next = DesktopBackground::ALL[(index + 1) % DesktopBackground::ALL.len()];
        let body = ui::menu_body(ui::menu_rect(DESKTOP_MENU, &desktop));
        desktop.event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: body.x,
            row: body.y + ((index + 1) % DesktopBackground::ALL.len()) as u16,
            modifiers: KeyModifiers::NONE,
        }));
        assert_eq!(desktop.background, next);
        assert!(desktop.menu.is_none());
        desktop.command(Command::SetBackground(background));
        desktop.command(Command::SetBackground(background));
        assert_checked(&mut desktop, background);
    }
}

#[test]
fn no_background_is_plain_and_patterns_have_their_expected_motion_and_clipping() {
    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Close);
    let area = geometry::workspace(desktop.area);
    let icons = DesktopIconLayout::new(area);
    let background_cells: Vec<_> = (area.y..area.bottom())
        .flat_map(|y| (area.x..area.right()).map(move |x| (x, y)))
        .filter(|(x, y)| {
            !icons
                .items
                .iter()
                .any(|(_, rect)| rect.contains((*x, *y).into()))
        })
        .collect();
    let mut patterns = Vec::new();

    for background in DesktopBackground::ALL {
        desktop.command(Command::SetBackground(background));
        desktop.tick = 0;
        let before = render(&mut desktop);
        let symbols: String = background_cells
            .iter()
            .map(|position| before[*position].symbol())
            .collect();

        if background == DesktopBackground::NoBackground {
            assert!(symbols.chars().all(|character| character == ' '));
            assert!(
                background_cells
                    .iter()
                    .all(|position| before[*position].bg == theme::BACKGROUND)
            );
        } else {
            assert!(symbols.contains("____"));
            assert!(!symbols.is_ascii());
        }

        desktop.tick = ANIMATION_SAMPLE_TICK;
        let after = render(&mut desktop);
        let changes = background_cells
            .iter()
            .filter(|position| before[**position] != after[**position])
            .count();
        assert_eq!(
            changes > 0,
            matches!(
                background,
                DesktopBackground::Stars | DesktopBackground::Matrix | DesktopBackground::Circuit
            )
        );
        assert!(!patterns.contains(&symbols));
        patterns.push(symbols);

        for (width, height) in [(1, 1), (2, 4), (12, 8), (40, 20), (TEST_WIDTH, TEST_HEIGHT)] {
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
}

#[test]
fn background_selection_preserves_windows_buffers_and_layout_state() {
    let (directory, mut desktop) = fixture();
    desktop.command(Command::Editor);
    key(&mut desktop, KeyCode::Char('x'));
    let editor = desktop.focused_app().unwrap();
    let windows: Vec<_> = desktop
        .windows
        .iter()
        .map(|window| (window.id, window.app, window.rect))
        .collect();

    for background in DesktopBackground::ALL {
        desktop.command(Command::SetBackground(background));
        assert_eq!(
            desktop
                .windows
                .iter()
                .map(|window| (window.id, window.app, window.rect))
                .collect::<Vec<_>>(),
            windows
        );
        assert_eq!(desktop.focused_app(), Some(editor));
        let App::Editor(editor) = &desktop.apps[&editor] else {
            panic!("expected Editor");
        };
        assert_eq!(editor.text.lines(), &["x"]);
        assert!(desktop.apps.values().any(|app| matches!(app, App::Files(files) if files.panels.iter().all(|panel| panel.path == directory.0))));
    }

    desktop.command(Command::Arrange(Layout::Floating));
    assert_eq!(desktop.background, DesktopBackground::NoBackground);
    desktop.command(Command::MinimizeAll);
    assert_eq!(desktop.background, DesktopBackground::NoBackground);
    desktop.command(Command::Restore);
    assert_eq!(desktop.background, DesktopBackground::NoBackground);
}
