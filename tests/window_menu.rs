#[path = "support/commander.rs"]
mod commander;
mod support;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use gridline::{
    desktop::{App, Command, Desktop, Dialog, menu_items},
    theme, ui,
};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Rect};

use support::{TempDirectory, wait_until};

const WINDOW_MENU: usize = 3;

fn fixture() -> (TempDirectory, Desktop) {
    let directory = TempDirectory::new();
    let mut desktop = commander::with_area(directory.0.clone(), false, Rect::new(0, 0, 180, 45));
    wait_until(|| {
        desktop.poll();

        desktop.apps.values().all(|app| {
            !matches!(app, App::Files(files) if files.panels.iter().any(|panel| panel.loading))
        })
    });

    (directory, desktop)
}

fn key(desktop: &mut Desktop, code: KeyCode, modifiers: KeyModifiers) {
    desktop.event(Event::Key(KeyEvent::new(code, modifiers)));
}

fn render(desktop: &mut Desktop) -> Buffer {
    let mut terminal =
        Terminal::new(TestBackend::new(desktop.area.width, desktop.area.height)).unwrap();
    terminal.draw(|frame| ui::render(frame, desktop)).unwrap();

    terminal.backend().buffer().clone()
}

fn open_item(desktop: &mut Desktop, command: Command) -> Rect {
    let index = menu_items(WINDOW_MENU)
        .iter()
        .position(|(_, item)| *item == command)
        .unwrap();
    desktop.menu = Some((WINDOW_MENU, index));
    let body = ui::menu_body(ui::menu_rect(WINDOW_MENU, desktop));

    Rect::new(body.x, body.y + index as u16, body.width, 1)
}

fn click(desktop: &mut Desktop, rect: Rect) {
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        desktop.event(Event::Mouse(MouseEvent {
            kind,
            column: rect.x + 1,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }));
    }
}

fn assert_item_style(desktop: &mut Desktop, command: Command, enabled: bool) {
    let rect = open_item(desktop, command);
    let buffer = render(desktop);
    let (label, _) = menu_items(WINDOW_MENU)
        .into_iter()
        .find(|(_, item)| *item == command)
        .unwrap();
    let row: String = (rect.x..rect.right())
        .map(|x| buffer[(x, rect.y)].symbol())
        .collect();
    assert!(row.contains(label));
    assert_eq!(
        buffer[(rect.x + 1, rect.y)].fg,
        if enabled { theme::ACCENT } else { theme::MUTED }
    );

    if !enabled {
        for x in rect.x..rect.x + label.len() as u16 + 3 {
            assert_eq!(buffer[(x, rect.y)].fg, theme::MUTED, "{command:?}");
            assert_eq!(buffer[(x, rect.y)].bg, theme::PANEL, "{command:?}");
        }
    }
}

#[test]
fn empty_desktop_disables_every_window_item_and_ignores_menu_activation() {
    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Close);
    assert!(desktop.windows.is_empty());

    for (_, command) in menu_items(WINDOW_MENU) {
        assert!(!desktop.command_enabled(command));
        assert_item_style(&mut desktop, command, false);
        let menu = desktop.menu;
        let notice = desktop.notice.clone();
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(desktop.menu, menu);
        key(
            &mut desktop,
            KeyCode::Char(command.menu_key()),
            KeyModifiers::NONE,
        );
        assert_eq!(desktop.menu, menu);
        let rect = open_item(&mut desktop, command);
        click(&mut desktop, rect);
        assert_eq!(desktop.menu, menu);
        assert_eq!(desktop.notice, notice);
        assert!(desktop.windows.is_empty());
        assert!(desktop.dialog.is_none());
        assert!(!desktop.is_resizing());
    }

    key(&mut desktop, KeyCode::Char('g'), KeyModifiers::CONTROL);
    key(&mut desktop, KeyCode::Char('r'), KeyModifiers::NONE);
    assert!(!desktop.is_resizing());
    assert!(desktop.notice.contains("unavailable"));
    assert!(!desktop.notice.contains("read-only"));
}

#[test]
fn one_focused_window_can_minimize_maximize_resize_and_close_but_cannot_cycle() {
    let (_directory, mut desktop) = fixture();
    assert!(!desktop.command_enabled(Command::Next));
    assert!(!desktop.command_enabled(Command::Restore));

    for command in [
        Command::Minimize,
        Command::Maximize,
        Command::Resize,
        Command::Close,
    ] {
        assert!(desktop.command_enabled(command));
        assert_item_style(&mut desktop, command, true);
    }

    let rect = open_item(&mut desktop, Command::Maximize);
    click(&mut desktop, rect);
    assert!(desktop.windows[0].maximized);
    assert!(desktop.command_enabled(Command::Maximize));
    assert!(!desktop.command_enabled(Command::Restore));
    open_item(&mut desktop, Command::Maximize);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(!desktop.windows[0].maximized);
    open_item(&mut desktop, Command::Close);
    key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
    assert!(desktop.windows.is_empty());
}

#[test]
fn minimized_only_window_enables_next_and_restore_and_disables_focused_actions() {
    let (_directory, mut desktop) = fixture();
    let id = desktop.focused;
    desktop.command(Command::Minimize);
    assert_eq!(desktop.focused, None);
    assert!(desktop.windows[0].minimized);

    for (_, command) in menu_items(WINDOW_MENU) {
        let enabled = matches!(command, Command::Next | Command::Restore);
        assert_eq!(desktop.command_enabled(command), enabled, "{command:?}");
        assert_item_style(&mut desktop, command, enabled);
    }

    open_item(&mut desktop, Command::Next);
    key(&mut desktop, KeyCode::Char('n'), KeyModifiers::NONE);
    assert_eq!(desktop.focused, id);
    assert!(!desktop.windows[0].minimized);
    assert!(!desktop.command_enabled(Command::Next));
    assert!(!desktop.command_enabled(Command::Restore));
    desktop.command(Command::Minimize);
    let rect = open_item(&mut desktop, Command::Restore);
    click(&mut desktop, rect);
    assert_eq!(desktop.focused, id);
    assert!(!desktop.windows[0].minimized);
}

#[test]
fn cycling_and_restore_follow_multiple_windows_and_recover_missing_focus() {
    let (_directory, mut desktop) = fixture();
    let first = desktop.focused;
    desktop.command(Command::Editor);
    let second = desktop.focused;
    assert!(desktop.command_enabled(Command::Next));
    assert!(!desktop.command_enabled(Command::Restore));
    let rect = open_item(&mut desktop, Command::Next);
    click(&mut desktop, rect);
    assert_eq!(desktop.focused, first);
    desktop.command(Command::Minimize);
    assert_eq!(desktop.focused, second);
    assert!(desktop.command_enabled(Command::Next));
    assert!(desktop.command_enabled(Command::Restore));
    desktop.command(Command::Restore);
    assert!(desktop.windows.iter().all(|window| !window.minimized));
    assert!(!desktop.command_enabled(Command::Restore));
    desktop.focused = None;

    for command in [
        Command::Minimize,
        Command::Maximize,
        Command::Resize,
        Command::Close,
    ] {
        assert!(!desktop.command_enabled(command));
    }

    assert!(desktop.command_enabled(Command::Next));
    desktop.command(Command::Next);
    assert!(desktop.focused.is_some());
}

#[test]
fn close_is_disabled_during_file_work_and_dirty_editors_still_offer_confirmation() {
    let (_directory, mut desktop) = fixture();
    let files_id = desktop.focused_app().unwrap();
    let App::Files(files) = desktop.apps.get_mut(&files_id).unwrap() else {
        panic!("Files")
    };

    files.busy = true;
    assert!(!desktop.command_enabled(Command::Close));
    assert_item_style(&mut desktop, Command::Close, false);
    desktop.command(Command::Close);
    assert!(desktop.apps.contains_key(&files_id));
    assert!(desktop.notice.contains("Wait"));
    let App::Files(files) = desktop.apps.get_mut(&files_id).unwrap() else {
        panic!("Files")
    };

    files.busy = false;
    assert!(desktop.command_enabled(Command::Close));
    desktop.command(Command::Editor);
    let editor_id = desktop.focused_app().unwrap();

    for loading in [true, false] {
        let App::Editor(editor) = desktop.apps.get_mut(&editor_id).unwrap() else {
            panic!("Editor")
        };

        editor.loading = loading;
        editor.saving = !loading;
        assert!(!desktop.command_enabled(Command::Close));
        open_item(&mut desktop, Command::Close);
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        assert!(desktop.apps.contains_key(&editor_id));
        assert!(desktop.dialog.is_none());
        assert!(desktop.menu.is_some());
    }

    let App::Editor(editor) = desktop.apps.get_mut(&editor_id).unwrap() else {
        panic!("Editor")
    };

    editor.saving = false;
    editor.paste("unsaved document");
    assert!(desktop.command_enabled(Command::Close));
    desktop.command(Command::Close);
    assert!(matches!(desktop.dialog, Some(Dialog::Confirm { .. })));
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(desktop.apps.contains_key(&editor_id));
}

#[test]
fn resize_cannot_start_twice_and_becomes_available_after_cancel() {
    let (_directory, mut desktop) = fixture();
    desktop.command(Command::Resize);
    assert!(desktop.is_resizing());
    assert!(!desktop.command_enabled(Command::Resize));
    desktop.command(Command::Resize);
    assert!(desktop.is_resizing());
    key(&mut desktop, KeyCode::Esc, KeyModifiers::NONE);
    assert!(!desktop.is_resizing());
    assert!(desktop.command_enabled(Command::Resize));
}

#[test]
fn minimize_all_from_each_menu_input_preserves_apps_and_restore_bounds() {
    for activation in ["Enter", "letter", "mouse"] {
        let (_directory, mut desktop) = fixture();
        let files_window = desktop.focused.unwrap();
        desktop.command(Command::Editor);
        let editor_id = desktop.focused_app().unwrap();
        desktop.event(Event::Paste("unsaved text stays open".into()));
        let layout = desktop.layout;
        let bounds: Vec<_> = desktop
            .windows
            .iter()
            .map(|window| (window.id, window.app, window.floating, window.maximized))
            .collect();

        // Fold a mixture of already-minimized and visible windows.
        desktop.focus(files_window);
        desktop.command(Command::Minimize);

        if activation == "Enter" {
            desktop.focused = None;
        }

        assert!(desktop.command_enabled(Command::MinimizeAll));
        assert_item_style(&mut desktop, Command::MinimizeAll, true);
        let item = open_item(&mut desktop, Command::MinimizeAll);

        match activation {
            "Enter" => key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE),
            "letter" => key(&mut desktop, KeyCode::Char('a'), KeyModifiers::NONE),
            "mouse" => click(&mut desktop, item),
            _ => unreachable!(),
        }

        assert!(desktop.windows.iter().all(|window| window.minimized));
        assert!(desktop.visible().is_empty());
        assert_eq!(desktop.focused, None);
        assert_eq!(desktop.layout, layout);
        assert_eq!(desktop.apps.len(), 2);
        assert!(desktop.dialog.is_none());
        assert!(!desktop.command_enabled(Command::MinimizeAll));
        assert!(desktop.command_enabled(Command::Restore));
        assert_item_style(&mut desktop, Command::MinimizeAll, false);
        open_item(&mut desktop, Command::Restore);
        key(&mut desktop, KeyCode::Enter, KeyModifiers::NONE);
        assert!(desktop.windows.iter().all(|window| !window.minimized));
        assert!(desktop.command_enabled(Command::MinimizeAll));
        let restored: Vec<_> = desktop
            .windows
            .iter()
            .map(|window| (window.id, window.app, window.floating, window.maximized))
            .collect();

        assert_eq!(restored, bounds);
        let App::Editor(editor) = &desktop.apps[&editor_id] else {
            panic!("Editor")
        };

        assert_eq!(editor.contents(), "unsaved text stays open");
        assert!(editor.dirty());
    }
}
