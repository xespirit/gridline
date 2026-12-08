#[path = "support/commander.rs"]
mod commander;
mod support;

use std::fs;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, AppId, Command, Desktop, FILES_GO_MENU, Placement, WindowId},
    geometry::{self, Layout},
    ui,
};
use ratatui::{
    Terminal,
    backend::TestBackend,
    layout::{Position, Rect},
};

use support::{TempDirectory, wait_until};

fn fixture() -> (TempDirectory, Desktop) {
    let directory = TempDirectory::new();
    fs::create_dir(directory.0.join("folder 資料")).unwrap();
    fs::write(directory.0.join("note.txt"), "note").unwrap();

    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 180, 60));
    desktop.command(Command::Editor);
    desktop.command(Command::Editor);
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| !matches!(app, App::Files(files) if files.panels.iter().any(|panel| panel.loading)))
    });

    (directory, desktop)
}

fn rect(desktop: &Desktop, id: WindowId) -> Rect {
    desktop
        .windows
        .iter()
        .find(|window| window.id == id)
        .unwrap()
        .rect
}

fn base_rects(desktop: &Desktop) -> Vec<(WindowId, Rect)> {
    desktop
        .windows
        .iter()
        .filter(|window| window.placement == Placement::Tiled)
        .map(|window| (window.id, window.rect))
        .collect()
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn mouse(desktop: &mut Desktop, kind: MouseEventKind, x: u16, y: u16, modifiers: KeyModifiers) {
    desktop.event(Event::Mouse(MouseEvent {
        kind,
        column: x,
        row: y,
        modifiers,
    }));
}

fn drag(desktop: &mut Desktop, from: (u16, u16), to: (u16, u16), modifiers: KeyModifiers) {
    mouse(
        desktop,
        MouseEventKind::Down(MouseButton::Left),
        from.0,
        from.1,
        modifiers,
    );
    mouse(
        desktop,
        MouseEventKind::Drag(MouseButton::Left),
        to.0,
        to.1,
        modifiers,
    );
    mouse(
        desktop,
        MouseEventKind::Up(MouseButton::Left),
        to.0,
        to.1,
        modifiers,
    );
}

fn terminal(desktop: &mut Desktop, id: AppId) -> &mut gridline::terminal::TerminalSession {
    let App::Terminal(terminal) = desktop.apps.get_mut(&id).unwrap() else {
        panic!("terminal")
    };

    terminal
}

#[test]
fn floating_windows_are_centered_and_do_not_change_any_existing_layout_bounds() {
    for layout in [
        Layout::Commander,
        Layout::Editing,
        Layout::Dashboard,
        Layout::Grid,
        Layout::Floating,
    ] {
        let (_directory, mut desktop) = fixture();
        desktop.command(Command::Arrange(layout));

        let before = base_rects(&desktop);
        let popup = desktop.add_floating(App::Editor(Box::default()));
        let area = geometry::workspace(desktop.area);
        assert_eq!(desktop.layout, layout);
        assert_eq!(desktop.focused, Some(popup));
        assert_eq!(rect(&desktop, popup), geometry::centered(area));
        assert_eq!(base_rects(&desktop), before);
        assert_eq!(desktop.windows.last().unwrap().id, popup);
        desktop.event(Event::Paste("keep popup buffer".into()));
        desktop.command(Command::Minimize);
        assert!(!desktop.visible().contains(&popup));
        desktop.focus(popup);
        assert_eq!(rect(&desktop, popup), geometry::centered(area));
        desktop.command(Command::Maximize);
        assert_eq!(desktop.visible(), vec![popup]);
        assert_eq!(rect(&desktop, popup), area);
        desktop.command(Command::Maximize);
        assert_eq!(rect(&desktop, popup), geometry::centered(area));

        let App::Editor(editor) = &desktop.apps[&desktop.focused_app().unwrap()] else {
            panic!("popup editor")
        };

        assert_eq!(editor.contents(), "keep popup buffer");

        for area in [
            Rect::new(0, 0, 120, 42),
            Rect::new(0, 0, 50, 16),
            Rect::new(0, 0, 2, 4),
        ] {
            desktop.resize(area);

            let mut screen = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
            screen
                .draw(|frame| ui::render(frame, &mut desktop))
                .unwrap();
            assert_eq!(
                rect(&desktop, popup).intersection(geometry::workspace(area)),
                rect(&desktop, popup)
            );
        }
    }
}

#[test]
fn floating_layer_stays_above_tiles_and_focus_raises_only_its_floating_peers() {
    let (_directory, mut desktop) = fixture();
    let base = desktop.windows[0].id;
    let first = desktop.add_floating(App::Editor(Box::default()));
    let second = desktop.add_floating(App::Editor(Box::default()));
    desktop.focus(first);
    assert_eq!(desktop.windows.last().unwrap().id, first);
    desktop.focus(base);
    assert_eq!(desktop.windows.last().unwrap().id, first);
    desktop.command(Command::Editor);
    assert_eq!(desktop.windows.last().unwrap().id, first);

    let popup = rect(&desktop, first);
    mouse(
        &mut desktop,
        MouseEventKind::Down(MouseButton::Left),
        popup.x + 5,
        popup.y + 5,
        KeyModifiers::NONE,
    );
    assert_eq!(desktop.focused, Some(first));

    let App::Editor(editor) = desktop
        .apps
        .get_mut(&desktop.focused_app().unwrap())
        .unwrap()
    else {
        panic!("popup editor")
    };

    editor.paste("TOP FLOATING LAYER");

    let mut screen = Terminal::new(TestBackend::new(180, 60)).unwrap();
    screen
        .draw(|frame| ui::render(frame, &mut desktop))
        .unwrap();

    let text: String = screen
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();

    assert!(text.contains("TOP FLOATING LAYER"));
    desktop.focus(second);
    assert_eq!(desktop.windows.last().unwrap().id, second);
    desktop.command(Command::Close);
    assert!(!desktop.visible().contains(&second));
    assert_eq!(desktop.windows.last().unwrap().id, first);
}

#[test]
fn floating_windows_preserve_zoomed_backgrounds_and_survive_layout_switches() {
    let (_directory, mut desktop) = fixture();
    let base = desktop.windows[0].id;
    desktop.focus(base);
    desktop.command(Command::Maximize);

    let bounds = rect(&desktop, base);
    let popup = desktop.add_floating(App::Editor(Box::default()));
    assert_eq!(rect(&desktop, base), bounds);
    assert_eq!(desktop.visible(), vec![base, popup]);

    let centered = rect(&desktop, popup);
    desktop.command(Command::Arrange(Layout::Grid));
    assert_eq!(rect(&desktop, popup), centered);
    desktop.command(Command::Arrange(Layout::Commander));
    desktop.resize(Rect::new(0, 0, 90, 22));
    assert!(desktop.visible().contains(&popup));
    desktop.focus(base);
    assert!(desktop.visible().contains(&popup));
    desktop.focus(popup);
    desktop.command(Command::Close);
    assert!(desktop.visible().contains(&base));
}

#[test]
fn file_go_and_context_menus_start_real_floating_shells_in_the_correct_directory() {
    use gridline::files::FileView;

    for view in [FileView::Icons, FileView::Details] {
        for method in 0..4 {
            let (directory, mut desktop) = fixture();
            let base = desktop.windows[0].id;
            desktop.focus(base);

            let app = desktop.focused_app().unwrap();
            let App::Files(files) = desktop.apps.get_mut(&app).unwrap() else {
                panic!("files")
            };

            files.active = 1;
            files.panels[1].set_view(view);

            let expected = if method == 1 {
                directory.0.join("folder 資料")
            } else {
                directory.0.clone()
            };

            if method == 1 || method == 2 {
                let name = if method == 1 {
                    "folder 資料"
                } else {
                    "note.txt"
                };

                let index = files.panels[1]
                    .entries
                    .iter()
                    .position(|entry| entry.name == name)
                    .unwrap();

                files.panels[1].selection.select(Some(index));
                desktop.open_file_context(app, 1, Position::new(24, 12));
            } else if method == 3 {
                desktop.open_directory_context(app, 1, Position::new(24, 12));
            } else {
                key(&mut desktop, KeyCode::Char('g'), KeyModifiers::ALT);
                assert_eq!(desktop.menu, Some((FILES_GO_MENU, 0)));
            }

            let before = base_rects(&desktop);
            key(&mut desktop, KeyCode::Char('W'), KeyModifiers::SHIFT);
            assert_eq!(desktop.layout, Layout::Commander);
            assert_eq!(base_rects(&desktop), before);

            let popup = desktop.focused.unwrap();
            assert_eq!(
                rect(&desktop, popup),
                geometry::centered(geometry::workspace(desktop.area))
            );

            let shell = desktop.focused_app().unwrap();
            terminal(&mut desktop, shell)
                .write(b"printf '__FLOAT_DIR__%s\\n' \"$PWD\"\n")
                .unwrap();
            wait_until(|| {
                desktop.poll();

                terminal(&mut desktop, shell)
                    .parser
                    .screen()
                    .contents()
                    .contains(&format!("__FLOAT_DIR__{}", expected.display()))
            });
            desktop.command(Command::Close);
            assert!(!desktop.apps.contains_key(&shell));
        }
    }
}

#[test]
fn floating_terminal_moves_and_resizes_without_retiling_or_restarting_its_shell() {
    let (_directory, mut desktop) = fixture();
    key(&mut desktop, KeyCode::Char('g'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('p'), KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Char('w'), KeyModifiers::NONE);

    let popup = desktop.focused.unwrap();
    let shell = desktop.focused_app().unwrap();
    let pid = terminal(&mut desktop, shell).process_id();
    let before = base_rects(&desktop);
    let bounds = rect(&desktop, popup);
    drag(
        &mut desktop,
        (bounds.x + 5, bounds.y),
        (bounds.x + 8, bounds.y + 2),
        KeyModifiers::NONE,
    );
    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(base_rects(&desktop), before);

    let bounds = rect(&desktop, popup);
    assert_eq!(
        bounds.x,
        geometry::centered(geometry::workspace(desktop.area)).x + 3
    );
    mouse(
        &mut desktop,
        MouseEventKind::Moved,
        bounds.right() - 1,
        bounds.y + 4,
        KeyModifiers::NONE,
    );
    assert_eq!(
        desktop.pointer_shape(),
        gridline::desktop::PointerShape::Horizontal
    );
    drag(
        &mut desktop,
        (bounds.right() - 1, bounds.y + 4),
        (bounds.right() - 7, bounds.y + 4),
        KeyModifiers::NONE,
    );
    assert_eq!(rect(&desktop, popup).width, bounds.width - 6);

    let bounds = rect(&desktop, popup);
    desktop.command(Command::Resize);
    key(&mut desktop, KeyCode::Left, KeyModifiers::NONE);
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(rect(&desktop, popup), bounds);
    assert_eq!(desktop.layout, Layout::Commander);
    desktop.command(Command::Resize);
    key(&mut desktop, KeyCode::Right, KeyModifiers::SHIFT);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(desktop.layout, Layout::Commander);
    assert_eq!(base_rects(&desktop), before);

    let body = geometry::content(rect(&desktop, popup));
    assert_eq!(terminal(&mut desktop, shell).process_id(), pid);
    terminal(&mut desktop, shell)
        .write(b"printf '__FLOAT_SIZE__'; stty size\n")
        .unwrap();
    wait_until(|| {
        desktop.poll();

        terminal(&mut desktop, shell)
            .parser
            .screen()
            .contents()
            .contains(&format!("__FLOAT_SIZE__{} {}", body.height, body.width))
    });
    desktop.resize(Rect::new(0, 0, 140, 45));
    assert_eq!(terminal(&mut desktop, shell).process_id(), pid);
    assert_eq!(terminal(&mut desktop, shell).parser.screen().size(), {
        let body = geometry::content(rect(&desktop, popup));
        (body.height, body.width)
    });
}
